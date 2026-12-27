use gpui_kit::prelude::*;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use super::Workspace;
use crate::actions::*;
use crate::app_state::AppState;
use crate::core::editor::Editor;
use crate::ui::notification;
use crate::ui::pane::TabContent;
use gpui_kit::component::WindowExt;

impl Workspace {
    pub(crate) fn on_action_open_file_dialog(&mut self, _: &OpenFileDialog, window: &mut Window, cx: &mut Context<Self>) {
        let path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_file").into_owned().into()),
        });

        let view = cx.entity();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            let action = crate::actions::OpenFile::new(path.to_string_lossy().to_string());
                            this.on_action_open_file(&action, window, cx);
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_open_file(&mut self, action: &OpenFile, window: &mut Window, cx: &mut Context<Self>) {
        let file_path = action.path.clone();
        let path = std::path::PathBuf::from(&file_path);
        let path = path.canonicalize().unwrap_or(path);

        // Check if path is already open in any group with matching format
        let requested_format = action.format.unwrap_or(crate::core::format::FileFormat::Binary);
        for group in self.pane_tree.read(cx).all_groups() {
            let tabs = group
                .read(cx)
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let doc_format = t.content.document(cx).and_then(|d| d.read().ok().map(|doc| doc.format));
                    (i, t.path(cx), doc_format)
                })
                .collect::<Vec<_>>();
            for (idx, tab_path, tab_format) in tabs {
                let is_same_file = tab_path
                    .as_ref()
                    .is_some_and(|tab_path| tab_path.canonicalize().unwrap_or_else(|_| tab_path.clone()) == path);
                let is_matching_format = action.format.is_none()
                    || tab_format.is_none()
                    || tab_format == Some(requested_format)
                    || (requested_format == crate::core::format::FileFormat::HexOrMot && tab_format.is_some_and(|f| f.is_import()));
                if is_same_file && is_matching_format {
                    group.update(cx, |g, cx| {
                        g.activate_tab(idx, window, cx);
                    });
                    self.pane_tree.update(cx, |tree, cx| {
                        tree.set_active_group(group.read(cx).id, cx);
                    });
                    self.sync_active_editor(window, cx);
                    if let Some(editor_view) = self.effective_editor_view(cx) {
                        editor_view.update(cx, |view, cx| {
                            view.focus_editor(window, cx);
                        });
                    }
                    if action.record_recent {
                        self.record_recent_file(path.clone(), action.format, cx);
                    }
                    cx.notify();
                    return;
                }
            }
        }

        if let Some(format) = action.format
            && format.is_import()
        {
            self.import_file_from_path(path, Some(format), action.record_recent, window, cx);
            return;
        }

        let view = cx.entity();
        let recent_path = path.clone();
        let record_recent = action.record_recent;
        cx.spawn_in(window, async move |_, window| {
            let document_service_opt = window.update(|_, cx| AppState::global(cx).document_service.clone()).ok();

            if let Some(document_service) = document_service_opt {
                match document_service.open_file(std::path::PathBuf::from(&file_path)).await {
                    Ok(document) => {
                        window
                            .update(|window, cx| {
                                view.update(cx, |this, cx| {
                                    if record_recent {
                                        this.record_recent_file(recent_path.clone(), Some(crate::core::format::FileFormat::Binary), cx);
                                    }
                                    this.open_editor_view(document, window, cx);
                                });
                            })
                            .ok();
                    }
                    Err(e) => {
                        let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                        eprintln!("Failed to open file: {:?}", e);
                        let _ = window.update(|window, cx| {
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_open_file", detail = detail).into_owned()),
                                cx,
                            );
                        });
                    }
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_open_diff(&mut self, action: &OpenDiff, window: &mut Window, cx: &mut Context<Self>) {
        let left_path = action.left_path.clone();
        let right_path = action.right_path.clone();

        cx.spawn_in(window, async move |this, window| {
            let app = this.update(window, |_, cx| AppState::global(cx).clone()).expect("AppState global");

            if let Some(workspace) = this.upgrade() {
                let left_result = app.document_service.open_file(std::path::PathBuf::from(left_path)).await;
                let right_result = app.document_service.open_file(std::path::PathBuf::from(right_path)).await;

                match (left_result, right_result) {
                    (Ok(left_document), Ok(right_document)) => {
                        let left_recent_path = left_document.read().ok().map(|document| document.path().to_path_buf());
                        let right_recent_path = right_document.read().ok().map(|document| document.path().to_path_buf());
                        let _ = workspace.update_in(window, |workspace_view, window, cx| {
                            if let Some(path) = left_recent_path {
                                workspace_view.record_recent_file(path, Some(crate::core::format::FileFormat::Binary), cx);
                            }
                            if let Some(path) = right_recent_path {
                                workspace_view.record_recent_file(path, Some(crate::core::format::FileFormat::Binary), cx);
                            }

                            let app = AppState::global(cx).clone();
                            let diff_result_task = app.diff_service.compute_diff(left_document.clone(), right_document.clone(), cx);

                            cx.spawn_in(window, async move |workspace, window| {
                                let diff_result = diff_result_task.await;

                                let _ = workspace.update_in(window, |workspace_view, window, cx| {
                                    use crate::ui::views::diff_view::DiffView;
                                    let initial_encoding = workspace_view.initial_diff_encoding(&left_document, &right_document, cx);
                                    let diff_view = cx.new(|cx| {
                                        let mut view = DiffView::new(left_document.clone(), right_document.clone(), window, cx);
                                        view.set_encoding(initial_encoding, cx);
                                        view.set_diff_result(diff_result.clone(), cx);
                                        view
                                    });

                                    let content = TabContent::new(diff_view);
                                    workspace_view.pane_tree.update(cx, |tree, cx| {
                                        tree.open_tab(content, window, cx);
                                    });
                                    workspace_view.sync_active_editor(window, cx);
                                    cx.notify();
                                });
                            })
                            .detach();
                        });
                    }
                    (Err(e), _) => {
                        let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                        eprintln!("Failed to open left diff file: {:?}", e);
                        let _ = window.update(|window, cx| {
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_open_diff", detail = detail).into_owned()),
                                cx,
                            );
                        });
                    }
                    (_, Err(e)) => {
                        let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                        eprintln!("Failed to open right diff file: {:?}", e);
                        let _ = window.update(|window, cx| {
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_open_diff", detail = detail).into_owned()),
                                cx,
                            );
                        });
                    }
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_select_for_compare(&mut self, action: &SelectForCompare, _window: &mut Window, cx: &mut Context<Self>) {
        crate::app_state::PendingCompareState::set(Some(action.path.clone()), cx);
        self.left_panel.update(cx, |panel, cx| {
            panel.file_tree.update(cx, |file_tree, cx| {
                file_tree.pending_compare_path = Some(action.path.clone());
                cx.notify();
            });
        });
    }

    pub(crate) fn on_action_compare_with_active_file(&mut self, action: &CompareWithActiveFile, window: &mut Window, cx: &mut Context<Self>) {
        let active_path = self.active_editor(cx).and_then(|ed| {
            let doc = ed.read(cx).document.read().ok()?;
            Some(doc.path().to_path_buf())
        });
        if let Some(active_p) = active_path {
            let left_path = active_p.to_string_lossy().to_string();
            let right_path = action.path.clone();
            if left_path != right_path {
                self.on_action_open_diff(&OpenDiff { left_path, right_path }, window, cx);
            }
        }
    }

    pub(crate) fn on_action_compare_open_files(&mut self, _: &CompareOpenFiles, window: &mut Window, cx: &mut Context<Self>) {
        let mut open_paths = Vec::new();
        for group in self.pane_tree.read(cx).all_groups() {
            for tab in group.read(cx).tabs() {
                if let Some(p) = tab.path(cx)
                    && p.is_absolute()
                    && !open_paths.contains(&p)
                {
                    open_paths.push(p);
                }
            }
        }

        if open_paths.len() >= 2 {
            let active_path = self.active_editor(cx).and_then(|ed| {
                let doc = ed.read(cx).document.read().ok()?;
                let p = doc.path().to_path_buf();
                p.is_absolute().then_some(p)
            });

            let (left, right) = if let Some(active_p) = active_path {
                let other = open_paths.iter().find(|p| *p != &active_p).unwrap_or(&open_paths[0]);
                (active_p, other.clone())
            } else {
                (open_paths[0].clone(), open_paths[1].clone())
            };

            self.on_action_open_diff(
                &OpenDiff {
                    left_path: left.to_string_lossy().to_string(),
                    right_path: right.to_string_lossy().to_string(),
                },
                window,
                cx,
            );
        } else if open_paths.len() == 1 {
            let left_path = open_paths[0].clone();
            let prompt_path = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(rust_i18n::t!("workspace.prompt_select_second_compare").into_owned().into()),
            });

            let view = cx.entity();
            cx.spawn_in(window, async move |_, window| {
                if let Some(right_path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                    window
                        .update(|window, cx| {
                            view.update(cx, |this, cx| {
                                this.on_action_open_diff(
                                    &OpenDiff {
                                        left_path: left_path.to_string_lossy().to_string(),
                                        right_path: right_path.to_string_lossy().to_string(),
                                    },
                                    window,
                                    cx,
                                );
                            });
                        })
                        .ok();
                }
            })
            .detach();
        }
    }

    pub(crate) fn on_action_compare_visible_panes(&mut self, _: &CompareVisiblePanes, window: &mut Window, cx: &mut Context<Self>) {
        let groups = self.pane_tree.read(cx).all_groups();
        if groups.len() >= 2 {
            let g0_path = groups[0].read(cx).active_tab().and_then(|t| t.path(cx)).filter(|p| p.is_absolute());
            let g1_path = groups[1].read(cx).active_tab().and_then(|t| t.path(cx)).filter(|p| p.is_absolute());
            if let (Some(left), Some(right)) = (g0_path, g1_path)
                && left != right
            {
                self.on_action_open_diff(
                    &OpenDiff {
                        left_path: left.to_string_lossy().to_string(),
                        right_path: right.to_string_lossy().to_string(),
                    },
                    window,
                    cx,
                );
            }
        }
    }

    pub(crate) fn on_action_export_bookmarks(&mut self, _: &ExportBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_editor(cx) else { return };
        let (parent_dir, target_file_name) = {
            let doc_lock = editor.read(cx).document.read().ok();
            let parent = doc_lock
                .as_ref()
                .and_then(|d| d.path().parent().filter(|p| p.exists()).map(|p| p.to_path_buf()));
            let file_name = doc_lock.as_ref().and_then(|d| d.path().file_name().map(|n| n.to_string_lossy().into_owned()));
            (parent, file_name)
        };
        let parent_dir = parent_dir.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
        let default_name = if let Some(name) = target_file_name
            && !name.is_empty()
            && name != "Untitled"
            && name != "untitled"
        {
            format!("{name}.bookmark.yaml")
        } else {
            "bookmarks.bookmark.yaml".to_string()
        };

        let prompt_path = cx.prompt_for_new_path(&parent_dir, Some(&default_name));

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(mut path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten() {
                if path.extension().is_none() {
                    path.set_extension("yaml");
                }

                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            if let Some(editor) = this.active_editor(cx) {
                                let ed = editor.read(cx);
                                let items = ed.bookmarks().snapshot();
                                let doc_path = ed.document.read().ok().map(|d| d.path().to_path_buf());
                                match crate::service::BookmarkService::export_to_file(&path, &items, doc_path.as_deref()) {
                                    Ok(()) => {
                                        window.push_notification(
                                            notification::success(rust_i18n::t!("workspace.notify_exported_bookmarks", count = items.len()).into_owned()),
                                            cx,
                                        );
                                    }
                                    Err(e) => {
                                        let detail = crate::ui::i18n::errors::format_bookmark_service_error(&e);
                                        eprintln!("Failed to export bookmarks: {}", detail);
                                        window.push_notification(
                                            notification::error(rust_i18n::t!("workspace.notify_failed_export_bookmarks", detail = detail).into_owned()),
                                            cx,
                                        );
                                    }
                                }
                            }
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_import_bookmarks(&mut self, _: &ImportBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_bookmarks_import").into_owned().into()),
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            if let Some(editor) = this.active_editor(cx) {
                                let doc_path = editor.read(cx).document.read().ok().map(|d| d.path().to_path_buf());
                                match crate::service::BookmarkService::import_from_file(&path) {
                                    Ok(items) => {
                                        let count = items.len();
                                        editor.update(cx, |ed, cx| {
                                            ed.bookmarks_mut().import_items(items);
                                            cx.notify();
                                        });
                                        window.push_notification(
                                            notification::success(rust_i18n::t!("workspace.notify_imported_bookmarks", count = count).into_owned()),
                                            cx,
                                        );
                                    }
                                    Err(e) => {
                                        let detail = crate::ui::i18n::errors::format_bookmark_service_error(&e);
                                        eprintln!("Failed to import bookmarks: {}", detail);
                                        window.push_notification(
                                            notification::error(rust_i18n::t!("workspace.notify_failed_import_bookmarks", detail = detail).into_owned()),
                                            cx,
                                        );
                                    }
                                }
                                if let Some(ref p) = doc_path {
                                    let service = crate::app_state::AppState::global(cx).document_service.clone();
                                    service.notify_document_changed(p, cx);
                                }
                            }
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_export_patterns(&mut self, _: &ExportPatterns, window: &mut Window, cx: &mut Context<Self>) {
        let parent_dir = self
            .active_editor(cx)
            .and_then(|ed| {
                ed.read(cx)
                    .document
                    .read()
                    .ok()
                    .and_then(|d| d.path().parent().filter(|p| p.exists()).map(|p| p.to_path_buf()))
            })
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));

        let prompt_path = cx.prompt_for_new_path(&parent_dir, Some("patterns.toml"));
        cx.spawn_in(window, async move |_, window| {
            if let Some(mut path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten() {
                if path.extension().is_none() {
                    path.set_extension("toml");
                }
                window
                    .update(|window, cx| {
                        let collection = cx
                            .try_global::<crate::service::PatternRegistry>()
                            .map(|reg| reg.collection.clone())
                            .unwrap_or_default();
                        let count = collection.total_rules();
                        match crate::service::PatternService::export_to_file(&path, &collection) {
                            Ok(()) => {
                                window.push_notification(
                                    notification::success(rust_i18n::t!("workspace.notify_exported_patterns", count = count).into_owned()),
                                    cx,
                                );
                            }
                            Err(e) => {
                                let detail = crate::ui::i18n::errors::format_pattern_service_error(&e);
                                eprintln!("Failed to export patterns: {detail}");
                                window.push_notification(
                                    notification::error(rust_i18n::t!("workspace.notify_failed_export_patterns", detail = detail).into_owned()),
                                    cx,
                                );
                            }
                        }
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_import_patterns(&mut self, _: &ImportPatterns, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_patterns_import").into_owned().into()),
        });

        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| match crate::service::PatternService::import_from_file(&path) {
                        Ok(imported) => {
                            let count = crate::service::PatternRegistry::mutate(cx, |col| col.merge_imported(imported));
                            window.push_notification(
                                notification::success(rust_i18n::t!("workspace.notify_imported_patterns", count = count).into_owned()),
                                cx,
                            );
                        }
                        Err(e) => {
                            let detail = crate::ui::i18n::errors::format_pattern_service_error(&e);
                            eprintln!("Failed to import patterns: {detail}");
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_import_patterns", detail = detail).into_owned()),
                                cx,
                            );
                        }
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn import_file_from_path(
        &mut self,
        path: PathBuf,
        format: Option<crate::core::format::FileFormat>,
        record_recent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            let document_service = window.update(|_, cx| AppState::global(cx).document_service.clone()).ok();
            let Some(document_service) = document_service else {
                return;
            };

            match document_service.open_or_import_file(path.clone(), format).await {
                Ok(opened) => {
                    window
                        .update(|window, cx| {
                            view.update(cx, |this, cx| {
                                let canonical_path = path.canonicalize().unwrap_or_else(|_| path.clone());
                                if record_recent {
                                    this.record_recent_file(canonical_path, Some(opened.detected_format), cx);
                                }
                                this.open_editor_view(opened.document, window, cx);
                                let format_label = crate::ui::i18n::labels::opened_document_format_label(opened.format);
                                let message = if opened.address_gaps_count > 0 {
                                    rust_i18n::t!(
                                        "workspace.notify_imported_format_with_gaps",
                                        format = format_label,
                                        segments = opened.address_gaps_count
                                    )
                                    .into_owned()
                                } else {
                                    rust_i18n::t!("workspace.notify_imported_format", format = format_label).into_owned()
                                };
                                window.push_notification(notification::success(message), cx);
                            });
                        })
                        .ok();
                }
                Err(e) => {
                    let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                    let _ = window.update(|window, cx| {
                        window.push_notification(
                            notification::error(rust_i18n::t!("workspace.notify_failed_import_file", detail = detail).into_owned()),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_import_hex_or_mot(&mut self, _: &crate::actions::ImportHexOrMot, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_hex_mot").into_owned().into()),
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.import_file_from_path(path, Some(crate::core::format::FileFormat::HexOrMot), true, window, cx);
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_import_base64(&mut self, _: &crate::actions::ImportBase64, window: &mut Window, cx: &mut Context<Self>) {
        let prompt_path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_base64").into_owned().into()),
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = prompt_path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.import_file_from_path(path, Some(crate::core::format::FileFormat::Base64), true, window, cx);
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    fn export_active_document_with_format(
        &mut self,
        format_label: String,
        default_ext: &'static str,
        export_fn: fn(&[u8], &crate::core::address_map::AddressMap, &crate::core::format::HexFormatOptions) -> Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor(cx) else {
            return;
        };
        let (document, default_name, parent_dir) = {
            let editor_read = editor.read(cx);
            let document = editor_read.document.clone();
            let (default_name, parent_dir) = {
                let document_read = document.read().expect("document read lock");
                let path = document_read.path();

                let stem = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty() && *s != "Untitled" && *s != "untitled")
                    .unwrap_or("untitled");
                let default_name = format!("{}.{}", stem, default_ext);

                let parent_dir = path
                    .parent()
                    .filter(|p| p.exists())
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/")));
                (default_name, parent_dir)
            };
            (document, default_name, parent_dir)
        };

        let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_name));
        cx.spawn_in(window, async move |_, window| {
            let Some(mut path) = prompt.await.ok().and_then(|result| result.ok()).flatten() else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(default_ext);
            }

            let task_opt = window
                .update(|_, cx| {
                    let service = AppState::global(cx).document_service.clone();
                    service.export_document_to_path(document, path.clone(), export_fn, cx)
                })
                .ok();

            let Some(task) = task_opt else {
                return;
            };

            match task.await {
                Ok(()) => {
                    let file_fallback = rust_i18n::t!("common.file").into_owned();
                    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(&file_fallback);
                    let message = rust_i18n::t!("workspace.notify_exported_format", format = format_label, file = file_name).into_owned();
                    let _ = window.update(|window, cx| {
                        window.push_notification(notification::success(message), cx);
                    });
                }
                Err(e) => {
                    let detail = crate::ui::i18n::errors::format_document_service_error(&e);
                    let message = rust_i18n::t!("workspace.notify_failed_export_format", format = format_label, detail = detail).into_owned();
                    let _ = window.update(|window, cx| {
                        window.push_notification(notification::error(message), cx);
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_export_base64(&mut self, _: &crate::actions::ExportBase64, window: &mut Window, cx: &mut Context<Self>) {
        self.export_active_document_with_format(
            rust_i18n::t!("formats.base64").into_owned(),
            "b64",
            |data, map, opts| crate::core::format::export_base64(data, map, opts).into_bytes(),
            window,
            cx,
        );
    }

    pub(crate) fn on_action_export_motorola_srec(&mut self, _: &crate::actions::ExportMotorolaSrec, window: &mut Window, cx: &mut Context<Self>) {
        self.export_active_document_with_format(
            rust_i18n::t!("formats.motorola_srec").into_owned(),
            "mot",
            |data, map, opts| crate::core::format::export_motorola_srec(data, map, opts).into_bytes(),
            window,
            cx,
        );
    }

    pub(crate) fn on_action_export_intel_hex(&mut self, _: &crate::actions::ExportIntelHex, window: &mut Window, cx: &mut Context<Self>) {
        self.export_active_document_with_format(
            rust_i18n::t!("formats.intel_hex").into_owned(),
            "hex",
            |data, map, opts| crate::core::format::export_intel_hex(data, map, opts).into_bytes(),
            window,
            cx,
        );
    }

    pub(crate) fn on_action_export_raw_binary(&mut self, _: &crate::actions::ExportRawBinary, window: &mut Window, cx: &mut Context<Self>) {
        self.export_active_document_with_format(
            rust_i18n::t!("formats.binary").into_owned(),
            "bin",
            |data, map, _| crate::core::format::export_raw_binary(data, map, 0x00),
            window,
            cx,
        );
    }

    pub(crate) fn on_action_export_diff_html(&mut self, _: &ExportDiffHtml, window: &mut Window, cx: &mut Context<Self>) {
        let Some(diff_view) = self.active_diff_view(cx) else {
            return;
        };

        let (context, left_path, right_path) = {
            let view = diff_view.read(cx);
            (view.export_dialog_context(cx), view.left_path(), view.right_path())
        };
        let defaults = cx.try_global::<crate::core::diff_export::DiffHtmlExportSettings>().cloned().unwrap_or_default();

        let workspace = cx.entity().clone();
        crate::ui::dialogs::diff_html_export_modal::open_diff_html_export_dialog(context, defaults, window, cx, move |chosen_settings, window, cx| {
            let left_path = left_path.clone();
            let right_path = right_path.clone();
            let diff_view = diff_view.clone();

            workspace.update(cx, |_, cx| {
                let parent_dir = left_path
                    .parent()
                    .filter(|p| p.exists())
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
                let default_name = crate::core::diff_export::default_diff_html_filename(&left_path, &right_path);

                let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_name));
                cx.spawn_in(window, async move |_, window| {
                    let Some(mut path) = prompt.await.ok().and_then(|result| result.ok()).flatten() else {
                        return;
                    };
                    if path.extension().is_none() {
                        path.set_extension("html");
                    }

                    let open_after = chosen_settings.open_after_export;
                    let task_opt = window
                        .update(|_, cx| {
                            let request = diff_view.read(cx).export_snapshot(chosen_settings, path.clone(), cx);
                            let service = AppState::global(cx).diff_service.clone();
                            service.export_diff_html(request, cx)
                        })
                        .ok();

                    let Some(task) = task_opt else {
                        return;
                    };

                    match task.await {
                        Ok(res) => {
                            let file_name = res.output_path.file_name().and_then(|n| n.to_str()).unwrap_or("report.html").to_string();
                            let rows_str = crate::core::format::format_with_commas(res.summary.exported_rows);
                            let msg = if res.summary.truncated {
                                rust_i18n::t!(
                                    "workspace.notify_exported_diff_html_truncated",
                                    file = file_name,
                                    rows = rows_str,
                                    omitted = crate::core::format::format_with_commas(res.summary.omitted_diff_chunks)
                                )
                                .into_owned()
                            } else {
                                rust_i18n::t!("workspace.notify_exported_diff_html", file = file_name, rows = rows_str).into_owned()
                            };

                            if open_after {
                                crate::service::diff_service::open_file_in_browser(&res.output_path);
                            }

                            let _ = window.update(|window, cx| {
                                window.push_notification(notification::success(msg), cx);
                            });
                        }
                        Err(e) => {
                            let detail = crate::ui::i18n::errors::format_diff_service_error(&e);
                            let _ = window.update(|window, cx| {
                                window.push_notification(
                                    notification::error(rust_i18n::t!("workspace.notify_failed_export_diff_html", detail = detail).into_owned()),
                                    cx,
                                );
                            });
                        }
                    }
                })
                .detach();
            });
        });
    }

    pub(crate) fn on_action_load_structure_definition(&mut self, _: &LoadStructureDefinition, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_editor(cx).is_none() {
            return;
        }

        let path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_ksy").into_owned().into()),
        });

        let view = cx.entity().clone();

        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut p| p.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.load_structure_definition_from_path(path, window, cx);
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_load_structure_definition_from_history(
        &mut self,
        action: &crate::actions::LoadStructureDefinitionFromHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_editor(cx).is_none() {
            return;
        }

        self.load_structure_definition_from_path(PathBuf::from(&action.path), window, cx);
    }

    pub(crate) fn load_structure_definition_from_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target_editor) = self.active_editor(cx) else { return };

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            enum LoadKsyResult {
                Ok(PathBuf, Box<crate::core::structure::KsyDefinition>, Option<String>),
                ReadErr(PathBuf, std::io::Error),
                ParseErr(serde_yaml::Error),
            }

            let load_task = window
                .update(|_, cx| {
                    cx.background_executor().spawn(async move {
                        let canonical_path = path.canonicalize().unwrap_or(path);
                        match crate::service::structure_service::load_ksy_for_ui(&canonical_path) {
                            Ok(loaded) => LoadKsyResult::Ok(canonical_path, Box::new(loaded.ksy), loaded.import_warning.map(|warning| warning.to_string())),
                            Err(crate::service::structure_service::KsyLoadError::Parse(err)) => LoadKsyResult::ParseErr(err),
                            Err(crate::service::structure_service::KsyLoadError::Read(err)) => LoadKsyResult::ReadErr(canonical_path, err),
                        }
                    })
                })
                .ok();
            let Some(load_task) = load_task else { return };

            match load_task.await {
                LoadKsyResult::Ok(canonical_path, ksy, import_warning) => {
                    if let Some(detail) = &import_warning {
                        eprintln!("KSY import warning for {:?}: {}", canonical_path, detail);
                    }
                    window
                        .update(|window, cx| {
                            view.update(cx, |this, cx| {
                                this.apply_loaded_structure_definition(target_editor, canonical_path, *ksy, window, cx);
                            });
                            if let Some(detail) = import_warning {
                                window.push_notification(
                                    notification::warning(rust_i18n::t!("workspace.notify_ksy_import_warning", detail = detail).into_owned()),
                                    cx,
                                );
                            }
                        })
                        .ok();
                }
                LoadKsyResult::ParseErr(e) => {
                    eprintln!("Failed to parse KSY definition: {}", e);
                    let _ = window.update(|window, cx| {
                        window.push_notification(
                            notification::error(rust_i18n::t!("workspace.notify_failed_parse_ksy", detail = e).into_owned()),
                            cx,
                        );
                    });
                }
                LoadKsyResult::ReadErr(failed_path, e) => {
                    eprintln!("Failed to read KSY file at {:?}: {}", failed_path, e);
                    let _ = window.update(|window, cx| {
                        window.push_notification(
                            notification::error(rust_i18n::t!("workspace.notify_failed_read_ksy", detail = e).into_owned()),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn apply_loaded_structure_definition(
        &mut self,
        target_editor: Entity<Editor>,
        path: PathBuf,
        ksy: crate::core::structure::KsyDefinition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ksy = Arc::new(ksy);
        let service = crate::app_state::AppState::global(cx).structure_service.clone();
        service.start_parse(&target_editor, ksy, cx);

        self.recent_definition_history.record(path);
        self.publish_recent_history(cx);
        if self.active_editor(cx).is_some_and(|editor| editor.entity_id() == target_editor.entity_id()) {
            self.left_panel.update(cx, |panel, cx| {
                panel.set_editor(Some(target_editor), cx);
                panel.set_tab(crate::ui::panels::left_panel::LeftPanelTab::Structure, cx);
            });
            self.set_left_panel_visible(true, window, cx);
        }
    }

    pub(crate) fn on_action_load_protobuf_schema(&mut self, _: &LoadProtobufSchema, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target_editor) = self.active_editor(cx) else {
            return;
        };

        let path = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_proto").into_owned().into()),
        });

        let view = cx.entity().clone();
        cx.spawn_in(window, async move |_, window| {
            let Some(path) = path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut p| p.pop()) else {
                return;
            };

            let load_task = window
                .update(|_, cx| {
                    cx.background_executor().spawn(async move {
                        let canonical_path = path.canonicalize().unwrap_or(path);
                        crate::service::structure_service::load_proto_for_ui(&canonical_path).map(|schema| (canonical_path, schema))
                    })
                })
                .ok();
            let Some(load_task) = load_task else { return };

            match load_task.await {
                Ok((canonical_path, schema)) => {
                    window
                        .update(|window, cx| {
                            view.update(cx, |this, cx| {
                                if this.active_editor(cx).is_some_and(|editor| editor.entity_id() == target_editor.entity_id()) {
                                    let schema = Arc::new(schema);
                                    this.left_panel.update(cx, |panel, cx| {
                                        panel.set_editor(Some(target_editor.clone()), cx);
                                        panel.set_tab(crate::ui::panels::left_panel::LeftPanelTab::Structure, cx);
                                        panel.struct_tree.update(cx, |struct_tree, cx| {
                                            struct_tree.apply_loaded_proto_schema(canonical_path, schema, window, cx);
                                        });
                                    });
                                    this.set_left_panel_visible(true, window, cx);
                                }
                            });
                        })
                        .ok();
                }
                Err(err) => {
                    let detail = crate::ui::i18n::errors::format_proto_load_error(&err);
                    let _ = window.update(|window, cx| {
                        window.push_notification(
                            notification::error(rust_i18n::t!("workspace.notify_failed_load_proto", detail = detail).into_owned()),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_remove_structure_definition_from_history(
        &mut self,
        action: &crate::actions::RemoveStructureDefinitionFromHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = PathBuf::from(&action.path);
        if self.recent_definition_history.remove(&path) {
            self.publish_recent_history(cx);
        }
    }

    pub(crate) fn on_action_remove_file_from_history(&mut self, action: &crate::actions::RemoveFileFromHistory, _: &mut Window, cx: &mut Context<Self>) {
        let path = PathBuf::from(&action.path);
        if self.recent_file_history.remove(&path) {
            self.publish_recent_history(cx);
        }
    }

    pub(crate) fn on_action_open_folder(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        let path = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_select_folder").into_owned().into()),
        });

        let left_panel = self.left_panel.clone();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = path.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut p| p.pop()) {
                window
                    .update(|_, cx| {
                        left_panel.update(cx, |p, cx| {
                            p.file_tree.update(cx, |ft, cx| {
                                ft.set_root_path(path, cx);
                            });
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_close_folder(&mut self, _: &CloseFolder, _: &mut Window, cx: &mut Context<Self>) {
        self.left_panel.update(cx, |p, cx| {
            p.file_tree.update(cx, |ft, cx| {
                ft.close_folder(cx);
            });
        });
    }

    fn active_document_editor(&self, cx: &App) -> Option<Entity<Editor>> {
        self.active_editor(cx)
            .or_else(|| self.active_diff_view(cx).map(|diff| diff.read(cx).active_side_editor()))
    }

    pub(crate) fn on_action_save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_document_editor(cx) else {
            return;
        };
        let (document, state_id, is_read_only, path, doc_format) = {
            let editor_read = editor.read(cx);
            let document = editor_read.document.clone();
            let document_read = document.read().expect("document read lock");
            (
                document.clone(),
                document_read.history().state_id(),
                document_read.is_read_only(),
                document_read.path().to_path_buf(),
                document_read.format,
            )
        };
        if is_read_only {
            window.push_notification(notification::warning(rust_i18n::t!("workspace.notify_cannot_save_read_only").into_owned()), cx);
            return;
        }
        if !path.exists() {
            self.on_action_save_as(&crate::actions::SaveAs, window, cx);
            return;
        }
        let service = AppState::global(cx).document_service.clone();
        let task = service.save_document(document.clone(), cx);
        let workspace = cx.entity().clone();

        cx.spawn_in(window, async move |_, window| {
            let result = task.await;
            let _ = window.update(|window, cx| {
                workspace.update(cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            let _ = service.finalize_save_state(&document, state_id, cx);
                            let recent_path = path.canonicalize().unwrap_or_else(|_| path.clone());
                            this.record_recent_file(recent_path, Some(doc_format), cx);
                            let file_name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| rust_i18n::t!("common.document").into_owned());
                            window.push_notification(
                                notification::success(rust_i18n::t!("workspace.notify_saved_file", file = file_name).into_owned()),
                                cx,
                            );
                            editor.update(cx, |_, cx| cx.notify());
                        }
                        Err(error) => {
                            let detail = crate::ui::i18n::errors::format_document_service_error(&error);
                            eprintln!("Failed to save document: {detail}");
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_save_document", detail = detail).into_owned()),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub(crate) fn on_action_toggle_read_only(&mut self, _: &ToggleReadOnly, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_document_editor(cx) else {
            return;
        };
        self.toggle_editor_read_only(editor, window, cx);
    }

    pub(crate) fn request_toggle_read_only(&mut self, group_id: usize, tab_id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.pane_tree.read(cx).find_group(group_id) else {
            return;
        };
        let Some(editor) = group.read(cx).tabs.iter().find(|t| t.id == tab_id).and_then(|tab| tab.content.editor(cx)) else {
            return;
        };
        self.toggle_editor_read_only(editor, window, cx);
    }

    pub(crate) fn toggle_editor_read_only(&mut self, editor: Entity<Editor>, window: &mut Window, cx: &mut Context<Self>) {
        let (document, is_read_only, is_dirty, title) = {
            let editor_read = editor.read(cx);
            let document = editor_read.document.clone();
            let document_read = document.read().expect("document read lock");
            let title = document_read
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| rust_i18n::t!("common.document").into_owned());
            (document.clone(), document_read.is_read_only(), document_read.is_dirty(), title)
        };

        if is_read_only {
            self.set_editor_read_only(&editor, false, cx);
            return;
        }

        if !is_dirty {
            self.set_editor_read_only(&editor, true, cx);
            return;
        }

        let title_str = rust_i18n::t!("workspace.prompt_unsaved_title").into_owned();
        let detail_str = rust_i18n::t!("workspace.prompt_save_before_read_only", title = &title).into_owned();
        let save_btn = rust_i18n::t!("workspace.prompt_save_and_read_only").into_owned();
        let cancel_btn = rust_i18n::t!("common.cancel").into_owned();
        let prompt = window.prompt(
            PromptLevel::Warning,
            &title_str,
            Some(&detail_str),
            &[save_btn.as_str(), cancel_btn.as_str()],
            cx,
        );
        let workspace = cx.entity();
        let service = AppState::global(cx).document_service.clone();

        cx.spawn_in(window, async move |_, window| {
            let Ok(choice) = prompt.await else {
                return;
            };
            if choice != 0 {
                return;
            }

            if save_single_dirty_document(&mut *window, &service, document.clone(), &title).await.is_err() {
                return;
            }

            let _ = window.update(|_, cx| {
                workspace.update(cx, |workspace, cx| {
                    let is_clean = document.read().map(|d| !d.is_dirty()).unwrap_or(false);
                    if is_clean {
                        workspace.set_editor_read_only(&editor, true, cx);
                    }
                    for group in workspace.pane_tree.read(cx).all_groups() {
                        group.update(cx, |_, cx| cx.notify());
                    }
                });
            });
        })
        .detach();
    }

    pub(crate) fn set_editor_read_only(&self, editor: &Entity<Editor>, read_only: bool, cx: &mut Context<Self>) {
        let (path, changed) = editor.update(cx, |editor, cx| {
            let mut document = editor.document.write().expect("document write lock");
            let changed = document.is_read_only() != read_only;
            if changed {
                document.set_read_only(read_only);
                cx.notify();
            }
            (document.path().to_path_buf(), changed)
        });

        if changed {
            let service = AppState::global(cx).document_service.clone();
            service.notify_document_changed(&path, cx);
            cx.notify();
        }
    }

    pub(crate) fn on_action_save_as(&mut self, _: &SaveAs, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.active_document_editor(cx) else {
            return;
        };
        let (document, state_id, default_name, parent_dir, default_ext, doc_format) = {
            let editor_read = editor.read(cx);
            let document = editor_read.document.clone();
            let document_read = document.read().expect("document read lock");
            let path = document_read.path();
            let default_ext = if document_read.format == crate::core::format::FileFormat::Base64 {
                "b64"
            } else {
                crate::core::format::recommended_extension(path, &document_read.address_map, &document_read.format_options)
            };

            let default_name = if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                if file_name.is_empty() || file_name == "Untitled" || file_name == "untitled" {
                    format!("untitled.{}", default_ext)
                } else if path.extension().is_none() {
                    format!("{}.{}", file_name, default_ext)
                } else {
                    file_name.to_string()
                }
            } else {
                format!("untitled.{}", default_ext)
            };

            let parent_dir = path
                .parent()
                .filter(|p| p.exists())
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/")));
            (
                document.clone(),
                document_read.history().state_id(),
                default_name,
                parent_dir,
                default_ext,
                document_read.format,
            )
        };
        let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_name));
        let workspace = cx.entity().clone();
        let service = AppState::global(cx).document_service.clone();

        cx.spawn_in(window, async move |_, window| {
            let Some(mut path) = prompt.await.ok().and_then(|result| result.ok()).flatten() else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension(default_ext);
            }
            let saved_format = crate::service::document_service::determine_export_format(&path, doc_format);
            let task = window.update(|_, cx| service.save_document_to_path(document.clone(), path.clone(), cx)).ok();
            let Some(task) = task else {
                return;
            };
            let result = task.await;
            let _ = window.update(|window, cx| {
                workspace.update(cx, |this, cx| {
                    match result {
                        Ok(()) => {
                            service.finalize_save_as_state(&document, path.clone(), state_id, cx);
                            let recent_path = path.canonicalize().unwrap_or_else(|_| path.clone());
                            this.record_recent_file(recent_path, Some(saved_format), cx);
                            let file_name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| rust_i18n::t!("common.document").into_owned());
                            window.push_notification(
                                notification::success(rust_i18n::t!("workspace.notify_saved_file", file = file_name).into_owned()),
                                cx,
                            );
                            for group in this.pane_tree.read(cx).all_groups() {
                                group.update(cx, |_, cx| cx.notify());
                            }
                            editor.update(cx, |_, cx| cx.notify());
                        }
                        Err(error) => {
                            let detail = crate::ui::i18n::errors::format_document_service_error(&error);
                            eprintln!("Failed to save document as: {detail}");
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_save_document", detail = detail).into_owned()),
                                cx,
                            );
                        }
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub(crate) fn open_about_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::ui::dialogs::about_modal::open_about_modal(window, cx);
    }

    pub(crate) fn confirm_close_tabs<F>(&mut self, tabs: &[crate::ui::pane::TabItem], window: &mut Window, cx: &mut Context<Self>, on_proceed: F)
    where
        F: FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    {
        let dirty_docs = collect_dirty_documents(tabs, cx);
        self.confirm_dirty_documents(dirty_docs, window, cx, on_proceed);
    }

    /// Confirms closing a subset of tabs, skipping dirty prompts for documents that remain open in another tab or split pane.
    pub(crate) fn confirm_close_tabs_excluding_open<F>(
        &mut self,
        closing_tabs: &[crate::ui::pane::TabItem],
        window: &mut Window,
        cx: &mut Context<Self>,
        on_proceed: F,
    ) where
        F: FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    {
        let closing_ids: std::collections::HashSet<usize> = closing_tabs.iter().map(|t| t.id).collect();
        let remaining_docs: Vec<Arc<RwLock<crate::core::document::Document>>> = self
            .pane_tree
            .read(cx)
            .all_groups()
            .into_iter()
            .flat_map(|group| {
                group
                    .read(cx)
                    .tabs
                    .iter()
                    .filter(|tab| !closing_ids.contains(&tab.id))
                    .flat_map(|tab| tab.content.documents(cx).into_iter().map(|(doc, _)| doc))
                    .collect::<Vec<_>>()
            })
            .collect();
        let dirty_docs = filter_dirty_documents_still_open(collect_dirty_documents(closing_tabs, cx), &remaining_docs);
        self.confirm_dirty_documents(dirty_docs, window, cx, on_proceed);
    }

    fn confirm_dirty_documents<F>(
        &mut self,
        dirty_docs: Vec<(Arc<RwLock<crate::core::document::Document>>, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
        on_proceed: F,
    ) where
        F: FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    {
        if dirty_docs.is_empty() {
            on_proceed(self, window, cx);
            return;
        }

        let dirty_titles: Vec<&str> = dirty_docs.iter().map(|(_, title)| title.as_str()).collect();
        let (detail, buttons) = format_unsaved_changes_prompt(&dirty_titles);
        let button_refs: Vec<&str> = buttons.iter().map(String::as_str).collect();
        let title_str = rust_i18n::t!("workspace.prompt_unsaved_title").into_owned();

        let prompt = window.prompt(PromptLevel::Warning, &title_str, Some(&detail), &button_refs, cx);

        let workspace = cx.entity().clone();
        let service = AppState::global(cx).document_service.clone();
        let on_proceed = Box::new(on_proceed);

        cx.spawn_in(window, async move |_, window| {
            let Ok(choice) = prompt.await else {
                return;
            };

            match choice {
                0 => {
                    for (doc, title) in dirty_docs {
                        if save_single_dirty_document(&mut *window, &service, doc, &title).await.is_err() {
                            return;
                        }
                    }

                    let _ = window.update(|window, cx| {
                        workspace.update(cx, |workspace, cx| {
                            on_proceed(workspace, window, cx);
                        });
                    });
                }
                1 => {
                    let _ = window.update(|window, cx| {
                        workspace.update(cx, |workspace, cx| {
                            on_proceed(workspace, window, cx);
                        });
                    });
                }
                _ => {}
            }
        })
        .detach();
    }

    pub(crate) fn on_action_open_scratchpad_dialog(&mut self, _: &crate::actions::OpenScratchpadDialog, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(rust_i18n::t!("workspace.prompt_open_scratchpad").into_owned().into()),
        });

        let view = cx.entity();
        cx.spawn_in(window, async move |_, window| {
            if let Some(path) = prompt.await.ok().and_then(|r| r.ok()).flatten().and_then(|mut v| v.pop()) {
                window
                    .update(|window, cx| {
                        view.update(cx, |this, cx| {
                            this.open_scratchpad_file(path, window, cx);
                        });
                    })
                    .ok();
            }
        })
        .detach();
    }

    pub(crate) fn on_action_export_scratchpad_as(&mut self, _: &crate::actions::ExportScratchpadAs, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scratchpad) = self.active_scratchpad(cx) else {
            return;
        };

        // First flush any pending changes
        scratchpad.update(cx, |sp, _| sp.save_sync());

        let default_name = format!("{}.md", scratchpad.read(cx).title_str().replace(['/', '\\'], "_"));
        let content = scratchpad.read(cx).content(cx);
        let parent_dir = scratchpad
            .read(cx)
            .file_path()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));

        let prompt = cx.prompt_for_new_path(&parent_dir, Some(&default_name));
        cx.spawn_in(window, async move |_, window| {
            if let Some(dest_path) = prompt.await.ok().and_then(|r| r.ok()).flatten() {
                if let Err(e) = std::fs::write(&dest_path, &content) {
                    window
                        .update(|window, cx| {
                            window.push_notification(
                                notification::error(rust_i18n::t!("workspace.notify_failed_export_scratchpad", detail = e).into_owned()),
                                cx,
                            );
                        })
                        .ok();
                } else {
                    window
                        .update(|window, cx| {
                            window.push_notification(
                                notification::success(rust_i18n::t!("workspace.notify_exported_scratchpad", path = dest_path.display()).into_owned()),
                                cx,
                            );
                        })
                        .ok();
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_action_delete_current_scratchpad(&mut self, _: &crate::actions::DeleteCurrentScratchpad, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scratchpad) = self.active_scratchpad(cx) else {
            return;
        };

        let target_scratchpad = scratchpad.clone();
        let is_right_panel = target_scratchpad == self.scratchpad_panel;
        let file_path = target_scratchpad.read(cx).file_path().to_path_buf();
        let title = target_scratchpad.read(cx).title_str().to_string();

        let prompt_title = rust_i18n::t!("workspace.prompt_delete_scratchpad_title").into_owned();
        let prompt_detail = rust_i18n::t!("workspace.prompt_delete_scratchpad_detail", title = title).into_owned();
        let delete_btn = rust_i18n::t!("common.delete").into_owned();
        let cancel_btn = rust_i18n::t!("common.cancel").into_owned();
        let prompt = window.prompt(
            PromptLevel::Warning,
            &prompt_title,
            Some(&prompt_detail),
            &[cancel_btn.as_str(), delete_btn.as_str()],
            cx,
        );

        let workspace = cx.entity();
        cx.spawn_in(window, async move |_, window| {
            let Ok(choice) = prompt.await else {
                return;
            };
            if choice != 1 {
                return;
            }

            // Perform deletion
            if let Err(error) = crate::service::ScratchService::delete_scratch(&file_path) {
                let detail = crate::ui::i18n::errors::format_scratch_service_error(&error);
                eprintln!("Failed to delete scratchpad {}: {detail}", file_path.display());
                let _ = window.update(|window, cx| {
                    window.push_notification(
                        notification::error(rust_i18n::t!("workspace.notify_failed_delete_scratchpad", title = title, detail = detail).into_owned()),
                        cx,
                    );
                });
                return;
            }

            window
                .update(|window, cx| {
                    workspace.update(cx, |this, cx| {
                        if is_right_panel {
                            if this.scratchpad_panel.read(cx).file_path() == file_path.as_path() {
                                this.scratchpad_panel.update(cx, |s, _| s.mark_deleted());
                                let recent = crate::service::ScratchService::list_scratches();
                                if let Some(entry) = recent.first() {
                                    let content = crate::service::ScratchService::load_scratch(&entry.path)
                                        .unwrap_or_else(|_| crate::ui::views::scratchpad_view::DEFAULT_SCRATCHPAD_CONTENT.to_string());
                                    let id = entry.id.unwrap_or(1);
                                    this.scratchpad_panel.update(cx, |s, cx| {
                                        s.load_file(id, entry.path.clone(), content, window, cx);
                                    });
                                } else {
                                    let path = crate::service::ScratchService::scratch_file_path(1).unwrap_or_else(|| std::path::PathBuf::from("scratch_1.md"));
                                    let target_file = this.active_file_path(cx);
                                    let content = crate::ui::views::scratchpad_view::default_content_for_target(target_file.as_deref(), None);
                                    this.scratchpad_panel.update(cx, |s, cx| {
                                        s.load_file(1, path, content, window, cx);
                                    });
                                }
                            }
                        } else {
                            target_scratchpad.update(cx, |s, _| s.mark_deleted());
                            let target_tab = this.pane_tree.read(cx).all_groups().into_iter().find_map(|group| {
                                let g = group.read(cx);
                                g.tabs()
                                    .iter()
                                    .find(|tab| {
                                        tab.content
                                            .downcast::<Entity<crate::ui::views::scratchpad_view::ScratchpadView>>()
                                            .is_some_and(|sp| sp == target_scratchpad)
                                    })
                                    .map(|tab| (g.id, tab.id))
                            });
                            if let Some((group_id, tab_id)) = target_tab {
                                this.pane_tree.update(cx, |tree, cx| {
                                    tree.request_close_tab(group_id, tab_id, cx);
                                });
                            }
                        }
                        this.sync_active_editor(window, cx);
                        crate::ui::menus::update_application_menus(cx);
                        window.push_notification(
                            notification::info(rust_i18n::t!("workspace.notify_deleted_scratchpad", title = title).into_owned()),
                            cx,
                        );
                        cx.notify();
                    });
                })
                .ok();
        })
        .detach();
    }
}

async fn save_single_dirty_document(
    window: &mut AsyncWindowContext,
    service: &crate::service::DocumentService,
    doc: Arc<RwLock<crate::core::document::Document>>,
    title: &str,
) -> Result<(), ()> {
    let (path, state_id, doc_format) = {
        let doc_read = match doc.read() {
            Ok(guard) => guard,
            Err(p) => p.into_inner(),
        };
        (doc_read.path().to_path_buf(), doc_read.history().state_id(), doc_read.format)
    };

    if !path.exists() {
        let parent_dir = path
            .parent()
            .filter(|p| p.exists())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
        let default_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled.bin".to_string());

        let prompt_opt = window.update(|_, cx| cx.prompt_for_new_path(&parent_dir, Some(&default_name))).ok();
        let Some(receiver) = prompt_opt else {
            return Err(());
        };
        let Some(mut new_path) = receiver.await.ok().and_then(|r| r.ok()).flatten() else {
            return Err(());
        };
        if let (None, Some(ext)) = (new_path.extension(), path.extension()) {
            new_path.set_extension(ext);
        }

        let saved_format = crate::service::document_service::determine_export_format(&new_path, doc_format);
        let Some(save_task) = window.update(|_, cx| service.save_document_to_path(doc.clone(), new_path.clone(), cx)).ok() else {
            return Err(());
        };
        if let Err(error) = save_task.await {
            let detail = crate::ui::i18n::errors::format_document_service_error(&error);
            eprintln!("Failed to save document before closing: {detail}");
            let _ = window.update(|window, cx| {
                window.push_notification(
                    notification::error(rust_i18n::t!("workspace.notify_failed_save_named", title = title, detail = detail).into_owned()),
                    cx,
                );
            });
            return Err(());
        }

        let _ = window.update(|_, cx| {
            service.finalize_save_as_state(&doc, new_path.clone(), state_id, cx);
            crate::settings::RecentHistoryState::record_file(new_path.clone(), Some(saved_format), cx);
        });
    } else {
        let Some(save_task) = window.update(|_, cx| service.save_document(doc.clone(), cx)).ok() else {
            return Err(());
        };
        if let Err(error) = save_task.await {
            let detail = crate::ui::i18n::errors::format_document_service_error(&error);
            eprintln!("Failed to save document before closing: {detail}");
            let _ = window.update(|window, cx| {
                window.push_notification(
                    notification::error(rust_i18n::t!("workspace.notify_failed_save_named", title = title, detail = detail).into_owned()),
                    cx,
                );
            });
            return Err(());
        }

        let _ = window.update(|_, cx| {
            let _ = service.finalize_save_state(&doc, state_id, cx);
            crate::settings::RecentHistoryState::record_file(path.clone(), Some(doc_format), cx);
        });
    }

    Ok(())
}

const MAX_DISPLAYED_UNSAVED_TITLES: usize = 5;

pub(crate) fn format_unsaved_changes_prompt(dirty_titles: &[&str]) -> (String, Vec<String>) {
    if dirty_titles.len() <= 1 {
        let fallback = rust_i18n::t!("common.document").into_owned();
        let title = dirty_titles.first().copied().filter(|s| !s.is_empty()).unwrap_or(&fallback);
        (
            rust_i18n::t!("workspace.prompt_save_before_closing_one", title = title).into_owned(),
            vec![
                rust_i18n::t!("common.save").into_owned(),
                rust_i18n::t!("common.dont_save").into_owned(),
                rust_i18n::t!("common.cancel").into_owned(),
            ],
        )
    } else {
        let mut detail = rust_i18n::t!("workspace.prompt_save_before_closing_many", count = dirty_titles.len()).into_owned();
        detail.push('\n');
        for title in dirty_titles.iter().take(MAX_DISPLAYED_UNSAVED_TITLES) {
            detail.push_str("\n• ");
            detail.push_str(title);
        }
        if let Some(remaining) = dirty_titles.len().checked_sub(MAX_DISPLAYED_UNSAVED_TITLES).filter(|&n| n > 0) {
            detail.push_str("\n• ");
            detail.push_str(&rust_i18n::t!("workspace.prompt_save_before_closing_more", count = remaining));
        }
        (
            detail,
            vec![
                rust_i18n::t!("common.save_all").into_owned(),
                rust_i18n::t!("common.dont_save").into_owned(),
                rust_i18n::t!("common.cancel").into_owned(),
            ],
        )
    }
}

pub(crate) fn deduplicate_dirty_documents(
    docs: Vec<(Arc<RwLock<crate::core::document::Document>>, String)>,
) -> Vec<(Arc<RwLock<crate::core::document::Document>>, String)> {
    let mut result: Vec<(Arc<RwLock<crate::core::document::Document>>, String)> = Vec::new();
    for (doc, title) in docs {
        let is_already_present = result.iter().any(|(existing_doc, _)| {
            Arc::ptr_eq(existing_doc, &doc)
                || existing_doc
                    .read()
                    .ok()
                    .and_then(|d1| doc.read().ok().map(|d2| d1.path() == d2.path()))
                    .unwrap_or(false)
        });
        if !is_already_present {
            result.push((doc, title));
        }
    }
    result
}

pub(crate) fn filter_dirty_documents_still_open(
    closing_docs: Vec<(Arc<RwLock<crate::core::document::Document>>, String)>,
    remaining_docs: &[Arc<RwLock<crate::core::document::Document>>],
) -> Vec<(Arc<RwLock<crate::core::document::Document>>, String)> {
    closing_docs
        .into_iter()
        .filter(|(doc, _)| {
            !remaining_docs
                .iter()
                .any(|rem| Arc::ptr_eq(rem, doc) || rem.read().ok().and_then(|d1| doc.read().ok().map(|d2| d1.path() == d2.path())).unwrap_or(false))
        })
        .collect()
}

pub(crate) fn collect_dirty_documents(tabs: &[crate::ui::pane::TabItem], cx: &App) -> Vec<(Arc<RwLock<crate::core::document::Document>>, String)> {
    let raw: Vec<_> = tabs
        .iter()
        .filter(|tab| tab.is_dirty(cx))
        .flat_map(|tab| tab.content.documents(cx))
        .filter(|(doc, _)| doc.read().map(|d| d.is_dirty()).unwrap_or(false))
        .collect();
    deduplicate_dirty_documents(raw)
}
