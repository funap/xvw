use super::model::YaraRuleSelectionState;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Pure tree representation of configured YARA rule sources (folders and `.yar`/`.yara` files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YaraRuleNode {
    Folder {
        name: String,
        path: PathBuf,
        is_root: bool,
        is_missing: bool,
        children: Vec<YaraRuleNode>,
    },
    File {
        name: String,
        path: PathBuf,
        is_root: bool,
        is_missing: bool,
    },
}

impl YaraRuleNode {
    /// Returns the display name of this node.
    pub fn name(&self) -> &str {
        match self {
            Self::Folder { name, .. } | Self::File { name, .. } => name,
        }
    }

    /// Returns the canonical (or configured) path of this node.
    pub fn path(&self) -> &Path {
        match self {
            Self::Folder { path, .. } | Self::File { path, .. } => path,
        }
    }

    /// Returns whether this node represents a user-configured root rule source.
    pub fn is_root(&self) -> bool {
        match self {
            Self::Folder { is_root, .. } | Self::File { is_root, .. } => *is_root,
        }
    }

    /// Returns whether this node points to a missing path on disk.
    pub fn is_missing(&self) -> bool {
        match self {
            Self::Folder { is_missing, .. } | Self::File { is_missing, .. } => *is_missing,
        }
    }
}

/// Aggregate enabled state for a folder node based on its non-missing descendant rule files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderToggleState {
    Empty,
    AllDisabled { total: usize },
    Partial { enabled: usize, total: usize },
    AllEnabled { total: usize },
}

impl FolderToggleState {
    /// Returns whether the folder's `Switch` should render in the checked (ON) state.
    pub fn switch_checked(&self) -> bool {
        matches!(self, Self::AllEnabled { .. })
    }

    /// Returns the target state applied when the user toggles the folder's `Switch`.
    ///
    /// `AllEnabled` turns everything OFF; `Partial` and `AllDisabled` complete to all ON.
    pub fn next_toggle_target(&self) -> bool {
        matches!(self, Self::AllDisabled { .. } | Self::Partial { .. })
    }

    /// Returns `(enabled, total)` counts across non-missing descendant files.
    pub fn counts(&self) -> (usize, usize) {
        match *self {
            Self::Empty => (0, 0),
            Self::AllDisabled { total } => (0, total),
            Self::Partial { enabled, total } => (enabled, total),
            Self::AllEnabled { total } => (total, total),
        }
    }
}

/// Single flattened row prepared for rendering the rule tree list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlattenedRuleRow {
    pub depth: usize,
    pub path: PathBuf,
    pub name: String,
    pub is_folder: bool,
    pub is_root: bool,
    pub is_missing: bool,
    pub is_expanded: bool,
    pub descendant_files: Vec<PathBuf>,
    pub descendant_folders: Vec<PathBuf>,
}

/// Returns `true` if `path` has a `.yar` or `.yara` extension (ASCII case-insensitive).
pub fn is_yara_rule_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("yar") || ext.eq_ignore_ascii_case("yara"))
}

/// Sorts rule tree nodes recursively: folders before files, case-insensitive alphabetical then exact name.
pub fn sort_rule_nodes(nodes: &mut [YaraRuleNode]) {
    for node in nodes.iter_mut() {
        if let YaraRuleNode::Folder { children, .. } = node {
            sort_rule_nodes(children);
        }
    }
    nodes.sort_by(|a, b| {
        let a_is_dir = matches!(a, YaraRuleNode::Folder { .. });
        let b_is_dir = matches!(b, YaraRuleNode::Folder { .. });
        b_is_dir
            .cmp(&a_is_dir)
            .then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase()))
            .then_with(|| a.name().cmp(b.name()))
    });
}

/// Collects all non-missing rule file paths inside `nodes`.
pub fn collect_all_files(nodes: &[YaraRuleNode]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_files_inner(nodes, &mut out);
    out
}

fn collect_files_inner(nodes: &[YaraRuleNode], out: &mut Vec<PathBuf>) {
    for node in nodes {
        match node {
            YaraRuleNode::Folder { children, .. } => collect_files_inner(children, out),
            YaraRuleNode::File { path, is_missing, .. } => {
                if !*is_missing {
                    out.push(path.clone());
                }
            }
        }
    }
}

/// Collects all enabled non-missing rule file paths inside `nodes`.
pub fn collect_enabled_files(nodes: &[YaraRuleNode], state: &YaraRuleSelectionState) -> Vec<PathBuf> {
    collect_all_files(nodes).into_iter().filter(|p| state.is_file_enabled(p)).collect()
}

/// Collects `(descendant_files, descendant_folders)` strictly below `node`.
pub fn collect_descendants(node: &YaraRuleNode) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    if let YaraRuleNode::Folder { children, .. } = node {
        collect_descendants_inner(children, &mut files, &mut folders);
    }
    (files, folders)
}

fn collect_descendants_inner(children: &[YaraRuleNode], files: &mut Vec<PathBuf>, folders: &mut Vec<PathBuf>) {
    for child in children {
        match child {
            YaraRuleNode::Folder {
                path, children: grandchildren, ..
            } => {
                folders.push(path.clone());
                collect_descendants_inner(grandchildren, files, folders);
            }
            YaraRuleNode::File { path, .. } => {
                files.push(path.clone());
            }
        }
    }
}

/// Computes the aggregate toggle state for a folder node based on its non-missing descendant files.
pub fn folder_toggle_state(node: &YaraRuleNode, state: &YaraRuleSelectionState) -> FolderToggleState {
    let YaraRuleNode::Folder { children, .. } = node else {
        return FolderToggleState::Empty;
    };
    let files = collect_all_files(children);
    let total = files.len();
    if total == 0 {
        return FolderToggleState::Empty;
    }
    let enabled = files.iter().filter(|p| state.is_file_enabled(p)).count();
    if enabled == 0 {
        FolderToggleState::AllDisabled { total }
    } else if enabled == total {
        FolderToggleState::AllEnabled { total }
    } else {
        FolderToggleState::Partial { enabled, total }
    }
}

/// Flattens the visible portion of `nodes` respecting `expanded_folders` and a case-insensitive filter.
///
/// When `filter_query` is non-empty, ancestor folders containing matching descendants are automatically
/// included and expanded so deeply nested rule files remain discoverable.
pub fn flatten_visible_rule_nodes(nodes: &[YaraRuleNode], expanded_folders: &HashSet<PathBuf>, filter_query: &str) -> Vec<FlattenedRuleRow> {
    let terms: Vec<String> = filter_query.split_whitespace().map(str::to_lowercase).collect();
    let mut rows = Vec::new();
    flatten_inner(nodes, 0, expanded_folders, &terms, false, &mut rows);
    rows
}

fn flatten_inner(
    nodes: &[YaraRuleNode],
    depth: usize,
    expanded_folders: &HashSet<PathBuf>,
    terms: &[String],
    ancestor_matched: bool,
    out: &mut Vec<FlattenedRuleRow>,
) -> bool {
    let has_filter = !terms.is_empty();
    let mut any_visible = false;

    for node in nodes {
        let name_lower = node.name().to_lowercase();
        let self_matches = !has_filter || ancestor_matched || terms.iter().all(|t| name_lower.contains(t));

        match node {
            YaraRuleNode::Folder {
                name,
                path,
                is_root,
                is_missing,
                children,
            } => {
                let (descendant_files, descendant_folders) = collect_descendants(node);
                if has_filter {
                    let mut child_rows = Vec::new();
                    let child_matched = flatten_inner(children, depth + 1, expanded_folders, terms, self_matches, &mut child_rows);
                    if self_matches || child_matched {
                        out.push(FlattenedRuleRow {
                            depth,
                            path: path.clone(),
                            name: name.clone(),
                            is_folder: true,
                            is_root: *is_root,
                            is_missing: *is_missing,
                            is_expanded: true,
                            descendant_files,
                            descendant_folders,
                        });
                        out.extend(child_rows);
                        any_visible = true;
                    }
                } else {
                    let is_expanded = expanded_folders.contains(path);
                    out.push(FlattenedRuleRow {
                        depth,
                        path: path.clone(),
                        name: name.clone(),
                        is_folder: true,
                        is_root: *is_root,
                        is_missing: *is_missing,
                        is_expanded,
                        descendant_files,
                        descendant_folders,
                    });
                    any_visible = true;
                    if is_expanded {
                        flatten_inner(children, depth + 1, expanded_folders, terms, false, out);
                    }
                }
            }
            YaraRuleNode::File {
                name,
                path,
                is_root,
                is_missing,
            } => {
                if self_matches {
                    out.push(FlattenedRuleRow {
                        depth,
                        path: path.clone(),
                        name: name.clone(),
                        is_folder: false,
                        is_root: *is_root,
                        is_missing: *is_missing,
                        is_expanded: false,
                        descendant_files: Vec::new(),
                        descendant_folders: Vec::new(),
                    });
                    any_visible = true;
                }
            }
        }
    }

    any_visible
}
