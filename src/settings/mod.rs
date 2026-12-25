pub mod appearance;
pub mod language;

use self::appearance::{Appearance, MAX_FONT_SIZE, MIN_FONT_SIZE};
use self::language::Language;
use crate::core::diff_export::DiffHtmlExportSettings;
use crate::core::editor::OverwriteDeleteBehavior;
use crate::core::encoding::Encoding;
use crate::core::layout::{BytesPerRow, DEFAULT_BYTES_PER_ROW, MAX_BYTES_PER_ROW, MIN_BYTES_PER_ROW};
use crate::core::radix::{ByteCategoryColors, ByteColoring, ByteGroupSize, ByteOrder, DisplayRadix, HexCase};
use crate::core::recent_history::{FileHistory, RecentFileEntry};
pub use crate::core::scratch::ScratchpadMode;
use crate::core::structure::DefinitionHistory;
pub use crate::core::structure::{DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS, DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD, MAX_STRUCTURE_YAML_SHA_THRESHOLD};
use crate::core::yara::YaraSettings;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, BorrowAppContext};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_LIGHT_THEME: &str = "Default Light";
pub const DEFAULT_DARK_THEME: &str = "Default Dark";

/// Default visibility setting for git-diff-style unsaved change markers.
pub const DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS: bool = true;

/// Global toggle controlling whether unsaved change markers are painted in the hex view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShowUnsavedChangeMarkers(pub bool);

impl Default for ShowUnsavedChangeMarkers {
    fn default() -> Self {
        Self(DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS)
    }
}

impl Deref for ShowUnsavedChangeMarkers {
    type Target = bool;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl From<bool> for ShowUnsavedChangeMarkers {
    fn from(value: bool) -> Self {
        Self(value)
    }
}

const APPLICATION_CONFIG_DIRECTORY: &str = "xvw";
const SETTINGS_FILE_NAME: &str = "settings.toml";

static SAVE_GENERATION: AtomicU64 = AtomicU64::new(0);
static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static SETTINGS_LOAD_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Deserializes a value using its `Deserialize` implementation, or falls back to `Default::default()`
/// if the value is invalid (e.g. unknown enum variant or mismatched type from an older version).
fn deserialize_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

fn table_field_or<T>(table: &toml::map::Map<String, toml::Value>, key: &str, default: T) -> T
where
    T: for<'de> Deserialize<'de>,
{
    table.get(key).cloned().and_then(|v| T::deserialize(v).ok()).unwrap_or(default)
}

fn deserialize_diff_html_export<'de, D>(deserializer: D) -> Result<DiffHtmlExportSettings, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    let Some(table) = value.as_table() else {
        return Ok(DiffHtmlExportSettings::default());
    };
    let d = DiffHtmlExportSettings::default();
    Ok(DiffHtmlExportSettings {
        scope: table_field_or(table, "scope", d.scope),
        context_rows: table_field_or(table, "context_rows", d.context_rows),
        max_rows: table_field_or(table, "max_rows", d.max_rows),
        layout: table_field_or(table, "layout", d.layout),
        theme: table_field_or(table, "theme", d.theme),
        inherit_view_display: table_field_or(table, "inherit_view_display", d.inherit_view_display),
        include_text_column: table_field_or(table, "include_text_column", d.include_text_column),
        include_checksums: table_field_or(table, "include_checksums", d.include_checksums),
        include_full_paths: table_field_or(table, "include_full_paths", d.include_full_paths),
        open_after_export: table_field_or(table, "open_after_export", d.open_after_export),
        interactive: table_field_or(table, "interactive", d.interactive),
        interactive_navigation: table_field_or(table, "interactive_navigation", d.interactive_navigation),
        interactive_view_toggles: table_field_or(table, "interactive_view_toggles", d.interactive_view_toggles),
        interactive_inspector: table_field_or(table, "interactive_inspector", d.interactive_inspector),
    }
    .sanitized())
}

fn deserialize_yara_settings<'de, D>(deserializer: D) -> Result<YaraSettings, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    let Some(table) = value.as_table() else {
        return Ok(YaraSettings::default());
    };
    let d = YaraSettings::default();
    let rule_sources = table
        .get("rule_sources")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|item| item.as_str().map(PathBuf::from)).collect::<Vec<_>>())
        .unwrap_or(d.rule_sources);
    Ok(YaraSettings {
        rule_sources,
        scan_timeout_secs: table_field_or(table, "scan_timeout_secs", d.scan_timeout_secs),
        max_matches_per_pattern: table_field_or(table, "max_matches_per_pattern", d.max_matches_per_pattern),
        relaxed_re_syntax: table_field_or(table, "relaxed_re_syntax", d.relaxed_re_syntax),
        inject_file_ext_vars: table_field_or(table, "inject_file_ext_vars", d.inject_file_ext_vars),
        disk_cache_max_mb: table_field_or(table, "disk_cache_max_mb", d.disk_cache_max_mb),
    }
    .sanitized())
}

fn deserialize_bytes_per_row<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(usize::deserialize(value).unwrap_or(DEFAULT_BYTES_PER_ROW))
}

fn deserialize_structure_yaml_sha_threshold<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(usize::deserialize(value).unwrap_or(DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD))
}

fn deserialize_structure_yaml_include_offsets<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(bool::deserialize(value).unwrap_or(DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS))
}

fn default_show_unsaved_change_markers() -> bool {
    DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS
}

fn deserialize_show_unsaved_change_markers<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(bool::deserialize(value).unwrap_or(DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS))
}

fn default_light_theme() -> String {
    DEFAULT_LIGHT_THEME.to_string()
}

fn default_dark_theme() -> String {
    DEFAULT_DARK_THEME.to_string()
}

/// User-configurable application settings persisted between launches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub appearance: Appearance,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub language: Language,
    #[serde(default = "default_light_theme", deserialize_with = "deserialize_or_default")]
    pub light_theme: String,
    #[serde(default = "default_dark_theme", deserialize_with = "deserialize_or_default")]
    pub dark_theme: String,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub theme_mode: ThemeMode,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub default_encoding: Encoding,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub default_radix: DisplayRadix,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub default_group_size: ByteGroupSize,
    #[serde(default, alias = "default_byte_order", deserialize_with = "deserialize_or_default")]
    pub default_endianness: ByteOrder,
    #[serde(default = "default_bytes_per_row", deserialize_with = "deserialize_bytes_per_row")]
    pub bytes_per_row: usize,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub byte_coloring: ByteColoring,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub byte_category_colors: ByteCategoryColors,
    #[serde(
        default = "default_structure_yaml_sha_threshold",
        alias = "structure_yaml_sha256_threshold",
        alias = "structure_yaml_binary_sha_threshold",
        deserialize_with = "deserialize_structure_yaml_sha_threshold"
    )]
    pub structure_yaml_sha_threshold: usize,
    #[serde(
        default = "default_structure_yaml_include_offsets",
        alias = "structure_yaml_include_offset",
        deserialize_with = "deserialize_structure_yaml_include_offsets"
    )]
    pub structure_yaml_include_offsets: bool,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub hex_case: HexCase,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub overwrite_delete_behavior: OverwriteDeleteBehavior,
    #[serde(default = "default_show_unsaved_change_markers", deserialize_with = "deserialize_show_unsaved_change_markers")]
    pub show_unsaved_change_markers: bool,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub recent_definition_paths: Vec<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub recent_file_paths: Vec<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub recent_files: Vec<RecentFileEntry>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub scratchpad: ScratchpadSettings,
    #[serde(default, deserialize_with = "deserialize_diff_html_export")]
    pub diff_html_export: DiffHtmlExportSettings,
    #[serde(default, deserialize_with = "deserialize_yara_settings")]
    pub yara: YaraSettings,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub dialog_directories: DialogDirectories,
}

pub const DEFAULT_SPLIT_RATIO: f32 = 0.5;
pub const MIN_SPLIT_RATIO: f32 = 0.1;
pub const MAX_SPLIT_RATIO: f32 = 0.9;
#[allow(dead_code)]
pub const DEFAULT_SPLIT_FALLBACK_WIDTH: f32 = 200.0;
pub const DEFAULT_SCRATCHPAD_PANEL_WIDTH: f32 = 340.0;
pub const MIN_SCRATCHPAD_PANEL_WIDTH: f32 = 180.0;
pub const MAX_SCRATCHPAD_PANEL_WIDTH: f32 = 1600.0;

fn default_split_ratio() -> f32 {
    DEFAULT_SPLIT_RATIO
}

fn default_panel_width() -> f32 {
    DEFAULT_SCRATCHPAD_PANEL_WIDTH
}

fn deserialize_split_ratio<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(f32::deserialize(value).unwrap_or(DEFAULT_SPLIT_RATIO))
}

fn deserialize_panel_width<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(f32::deserialize(value).unwrap_or(DEFAULT_SCRATCHPAD_PANEL_WIDTH))
}

/// Scratchpad layout and display mode settings persisted between launches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadSettings {
    #[serde(default, alias = "last_mode", deserialize_with = "deserialize_or_default")]
    pub mode: ScratchpadMode,
    #[serde(default = "default_split_ratio", deserialize_with = "deserialize_split_ratio")]
    pub split_ratio: f32,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub split_width: Option<f32>,
    #[serde(default = "default_panel_width", alias = "right_panel_width", deserialize_with = "deserialize_panel_width")]
    pub panel_width: f32,
    #[serde(default, alias = "last_file", alias = "last_opened_file", deserialize_with = "deserialize_or_default")]
    pub last_open_file: Option<PathBuf>,
}

impl gpui_kit::Global for ScratchpadSettings {}

impl Default for ScratchpadSettings {
    fn default() -> Self {
        Self {
            mode: ScratchpadMode::Edit,
            split_ratio: DEFAULT_SPLIT_RATIO,
            split_width: None,
            panel_width: DEFAULT_SCRATCHPAD_PANEL_WIDTH,
            last_open_file: None,
        }
    }
}

impl ScratchpadSettings {
    /// Sets the global display mode.
    pub fn set_mode(&mut self, mode: ScratchpadMode) {
        self.mode = mode;
    }

    /// Sets the global split ratio and optional cached width.
    pub fn set_split_ratio(&mut self, ratio: f32, width: Option<f32>) {
        self.split_ratio = ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
        self.split_width = width;
    }

    /// Sets the scratchpad right panel width in workspace.
    pub fn set_panel_width(&mut self, width: f32) {
        self.panel_width = width.clamp(MIN_SCRATCHPAD_PANEL_WIDTH, MAX_SCRATCHPAD_PANEL_WIDTH);
    }

    /// Sets the last opened scratchpad file path.
    pub fn set_last_open_file(&mut self, path: Option<PathBuf>) {
        self.last_open_file = path;
    }
}

fn default_bytes_per_row() -> usize {
    DEFAULT_BYTES_PER_ROW
}

fn default_structure_yaml_sha_threshold() -> usize {
    DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD
}

fn default_structure_yaml_include_offsets() -> bool {
    DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS
}

/// Application-wide recent-path histories shared by all workspace windows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentHistoryState {
    pub definitions: DefinitionHistory,
    pub files: FileHistory,
}

impl gpui_kit::Global for RecentHistoryState {}

impl RecentHistoryState {
    /// Creates the in-memory histories from persisted settings.
    pub fn from_settings(settings: &Settings) -> Self {
        let files = if !settings.recent_files.is_empty() {
            FileHistory::from_entries(settings.recent_files.clone())
        } else {
            FileHistory::from_paths(settings.recent_file_paths.clone())
        };
        Self {
            definitions: DefinitionHistory::from_paths(settings.recent_definition_paths.clone()),
            files,
        }
    }

    /// Records a file path and format in the global recent file history and persists settings.
    pub fn record_file(path: PathBuf, format: Option<crate::core::format::FileFormat>, cx: &mut App) {
        let canonical_path = path.canonicalize().unwrap_or(path);
        if cx.has_global::<Self>() {
            cx.update_global::<Self, _>(|state, _| {
                state.files.record(canonical_path, format);
            });
            save_current(cx);
        }
    }
}

/// Categories of open-file and folder dialogs that maintain independent last-used directories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DialogDirectoryKind {
    Binary,
    Ksy,
    Proto,
    Folder,
}

/// Persisted last-used directory per open-file/folder dialog category.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DialogDirectories {
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub binary: Option<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub ksy: Option<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub proto: Option<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_or_default")]
    pub folder: Option<PathBuf>,
}

impl gpui_kit::Global for DialogDirectories {}

fn normalize_directory(dir: Option<PathBuf>) -> Option<PathBuf> {
    dir.filter(|path| !path.as_os_str().is_empty())
}

fn resolve_existing_directory(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    if path.is_dir() {
        return Some(path.to_path_buf());
    }
    for ancestor in path.ancestors().skip(1) {
        if !ancestor.as_os_str().is_empty() && ancestor.parent().is_some() && ancestor.is_dir() {
            return Some(ancestor.to_path_buf());
        }
    }
    None
}

impl DialogDirectories {
    /// Returns the stored last-used directory for `kind`, if any.
    pub fn get(&self, kind: DialogDirectoryKind) -> Option<&Path> {
        match kind {
            DialogDirectoryKind::Binary => self.binary.as_deref(),
            DialogDirectoryKind::Ksy => self.ksy.as_deref(),
            DialogDirectoryKind::Proto => self.proto.as_deref(),
            DialogDirectoryKind::Folder => self.folder.as_deref(),
        }
    }

    /// Sets the stored last-used directory for `kind`, normalizing empty paths to `None`.
    pub fn set(&mut self, kind: DialogDirectoryKind, dir: Option<PathBuf>) {
        let normalized = normalize_directory(dir);
        match kind {
            DialogDirectoryKind::Binary => self.binary = normalized,
            DialogDirectoryKind::Ksy => self.ksy = normalized,
            DialogDirectoryKind::Proto => self.proto = normalized,
            DialogDirectoryKind::Folder => self.folder = normalized,
        }
    }

    /// Records the parent directory of a selected file for `kind` without filesystem I/O.
    ///
    /// Returns `true` only if the stored directory changed.
    pub fn record_file_path(&mut self, kind: DialogDirectoryKind, file_path: &Path) -> bool {
        let Some(parent) = file_path.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf) else {
            return false;
        };
        if self.get(kind) == Some(parent.as_path()) {
            return false;
        }
        self.set(kind, Some(parent));
        true
    }

    /// Records a selected directory path directly for `kind` without filesystem I/O.
    ///
    /// Returns `true` only if the stored directory changed.
    pub fn record_directory_path(&mut self, kind: DialogDirectoryKind, dir_path: &Path) -> bool {
        if dir_path.as_os_str().is_empty() || self.get(kind) == Some(dir_path) {
            return false;
        }
        self.set(kind, Some(dir_path.to_path_buf()));
        true
    }

    /// Clears any empty paths stored in this struct.
    pub fn sanitized(mut self) -> Self {
        self.binary = normalize_directory(self.binary);
        self.ksy = normalize_directory(self.ksy);
        self.proto = normalize_directory(self.proto);
        self.folder = normalize_directory(self.folder);
        self
    }

    /// Resolves the best existing starting directory for `kind`, falling back to `recent_history`.
    pub fn resolve_starting_directory(&self, kind: DialogDirectoryKind, recent_history: Option<&RecentHistoryState>) -> Option<PathBuf> {
        if let Some(saved) = self.get(kind).and_then(resolve_existing_directory) {
            return Some(saved);
        }

        let history = recent_history?;
        let fallback_file = match kind {
            DialogDirectoryKind::Binary => history.files.entries().first().map(|entry| entry.path.as_path()),
            DialogDirectoryKind::Ksy => history.definitions.paths().first().map(PathBuf::as_path),
            DialogDirectoryKind::Proto | DialogDirectoryKind::Folder => None,
        }?;
        let parent = fallback_file.parent().filter(|p| !p.as_os_str().is_empty())?;
        resolve_existing_directory(parent)
    }

    /// Reads global state to resolve the initial directory for a dialog of `kind`.
    pub fn starting_directory_for(kind: DialogDirectoryKind, cx: &App) -> Option<PathBuf> {
        let recent_history = cx.try_global::<RecentHistoryState>();
        if let Some(dirs) = cx.try_global::<Self>() {
            dirs.resolve_starting_directory(kind, recent_history)
        } else {
            Self::default().resolve_starting_directory(kind, recent_history)
        }
    }

    /// Records a selected file's parent directory in the global state and persists settings if changed.
    pub fn record_selected_file(kind: DialogDirectoryKind, file_path: &Path, cx: &mut App) {
        if cx.has_global::<Self>() {
            let mut changed = false;
            cx.update_global::<Self, _>(|dirs, _| {
                changed = dirs.record_file_path(kind, file_path);
            });
            if changed {
                save_current(cx);
            }
        }
    }

    /// Records a selected directory path directly in the global state and persists settings if changed.
    pub fn record_selected_directory(kind: DialogDirectoryKind, dir_path: &Path, cx: &mut App) {
        if cx.has_global::<Self>() {
            let mut changed = false;
            cx.update_global::<Self, _>(|dirs, _| {
                changed = dirs.record_directory_path(kind, dir_path);
            });
            if changed {
                save_current(cx);
            }
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            language: Language::default(),
            light_theme: DEFAULT_LIGHT_THEME.to_string(),
            dark_theme: DEFAULT_DARK_THEME.to_string(),
            theme_mode: ThemeMode::Light,
            default_encoding: Encoding::default(),
            default_radix: DisplayRadix::default(),
            default_group_size: ByteGroupSize::default(),
            default_endianness: ByteOrder::default(),
            bytes_per_row: DEFAULT_BYTES_PER_ROW,
            byte_coloring: ByteColoring::default(),
            byte_category_colors: ByteCategoryColors::default(),
            structure_yaml_sha_threshold: DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD,
            structure_yaml_include_offsets: true,
            hex_case: HexCase::default(),
            overwrite_delete_behavior: OverwriteDeleteBehavior::default(),
            show_unsaved_change_markers: DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS,
            recent_definition_paths: Vec::new(),
            recent_file_paths: Vec::new(),
            recent_files: Vec::new(),
            scratchpad: ScratchpadSettings::default(),
            diff_html_export: DiffHtmlExportSettings::default(),
            yara: YaraSettings::default(),
            dialog_directories: DialogDirectories::default(),
        }
    }
}

fn backup_corrupted_settings(path: &Path) {
    let backup_path = path.with_extension("toml.bak");
    if let Err(error) = fs::copy(path, &backup_path) {
        eprintln!("Failed to create backup of settings file at {}: {error}", backup_path.display());
    } else {
        eprintln!("Backed up previous settings file to {}", backup_path.display());
    }
}

impl Settings {
    /// Loads settings from the platform configuration directory.
    ///
    /// Missing or invalid files are ignored and replaced with the defaults so
    /// a damaged preferences file cannot prevent the application from starting.
    /// When loading fails due to a damaged or incompatible file, a backup copy
    /// (.bak) is automatically created so user settings are not irreversibly lost.
    pub fn load() -> Self {
        let Some(path) = settings_path() else {
            return Self::default();
        };

        match Self::load_from(&path) {
            Ok(settings) => settings,
            Err(SettingsError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("Failed to load settings from {}: {error}", path.display());
                SETTINGS_LOAD_FAILED.store(true, Ordering::Release);
                backup_corrupted_settings(&path);
                Self::default()
            }
        }
    }

    /// Loads and validates settings from an explicit file path.
    pub fn load_from(path: &Path) -> Result<Self, SettingsError> {
        let contents = fs::read_to_string(path)?;
        let settings: Self = toml::from_str(&contents)?;
        Ok(settings.sanitized())
    }

    /// Creates a settings snapshot from the application's current globals.
    pub fn from_app(cx: &App) -> Self {
        let recent_history = cx.global::<RecentHistoryState>();
        let theme = Theme::global(cx);
        Self {
            appearance: cx.global::<Appearance>().clone(),
            language: cx.try_global::<Language>().copied().unwrap_or_default(),
            light_theme: theme.light_theme.name.to_string(),
            dark_theme: theme.dark_theme.name.to_string(),
            theme_mode: theme.mode,
            default_encoding: *cx.global::<Encoding>(),
            default_radix: *cx.global::<DisplayRadix>(),
            default_group_size: *cx.global::<ByteGroupSize>(),
            default_endianness: *cx.global::<ByteOrder>(),
            bytes_per_row: cx.global::<BytesPerRow>().0,
            byte_coloring: *cx.global::<ByteColoring>(),
            byte_category_colors: *cx.global::<ByteCategoryColors>(),
            structure_yaml_sha_threshold: cx.global::<crate::core::structure::StructureYamlShaThreshold>().0,
            structure_yaml_include_offsets: cx.global::<crate::core::structure::StructureYamlIncludeOffsets>().0,
            hex_case: cx.try_global::<HexCase>().copied().unwrap_or_default(),
            overwrite_delete_behavior: cx.try_global::<OverwriteDeleteBehavior>().copied().unwrap_or_default(),
            show_unsaved_change_markers: cx
                .try_global::<ShowUnsavedChangeMarkers>()
                .map(|s| s.0)
                .unwrap_or(DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS),
            recent_definition_paths: recent_history.definitions.paths().to_vec(),
            recent_file_paths: recent_history.files.paths(),
            recent_files: recent_history.files.entries().to_vec(),
            scratchpad: cx.try_global::<ScratchpadSettings>().cloned().unwrap_or_default(),
            diff_html_export: cx.try_global::<DiffHtmlExportSettings>().cloned().unwrap_or_default(),
            yara: cx.try_global::<YaraSettings>().cloned().unwrap_or_default(),
            dialog_directories: cx.try_global::<DialogDirectories>().cloned().unwrap_or_default(),
        }
    }

    /// Saves settings to an explicit file path.
    pub fn save_to(&self, path: &Path) -> Result<(), SettingsError> {
        let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
        if let Some(parent) = parent {
            fs::create_dir_all(parent)?;
        }

        let contents = toml::to_string_pretty(&self.clone().sanitized())?;
        fs::write(path, contents)?;
        Ok(())
    }

    /// Schedules a background save of these settings.
    ///
    /// Saving is serialized and superseded snapshots are skipped, so typing in
    /// a settings input cannot leave an older value on disk after a newer save.
    pub fn save_async(&self, cx: &App) {
        let Some(path) = settings_path() else {
            return;
        };

        let generation = SAVE_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
        let settings = self.clone();
        cx.background_executor()
            .spawn(async move {
                let lock = SAVE_LOCK.get_or_init(|| Mutex::new(()));
                let _guard = lock.lock().expect("settings save lock");
                if SAVE_GENERATION.load(Ordering::Acquire) != generation {
                    return;
                }

                if let Err(error) = settings.save_to(&path) {
                    eprintln!("Failed to save settings to {}: {error}", path.display());
                }
            })
            .detach();
    }

    fn sanitized(mut self) -> Self {
        let defaults = Appearance::default();
        if self.appearance.font_family.trim().is_empty() {
            self.appearance.font_family = defaults.font_family;
        }
        if !self.appearance.font_size.is_finite() || !(MIN_FONT_SIZE..=MAX_FONT_SIZE).contains(&self.appearance.font_size) {
            self.appearance.font_size = defaults.font_size;
        }
        if self.light_theme.trim().is_empty() {
            self.light_theme = DEFAULT_LIGHT_THEME.to_string();
        }
        if self.dark_theme.trim().is_empty() {
            self.dark_theme = DEFAULT_DARK_THEME.to_string();
        }
        if !(MIN_BYTES_PER_ROW..=MAX_BYTES_PER_ROW).contains(&self.bytes_per_row) {
            self.bytes_per_row = DEFAULT_BYTES_PER_ROW;
        }
        if self.byte_coloring == ByteColoring::Custom || self.byte_category_colors != ByteCategoryColors::default() {
            self.byte_coloring = ByteColoring::from_colors(self.byte_category_colors);
        } else if let Some(preset_colors) = self.byte_coloring.colors() {
            self.byte_category_colors = preset_colors;
        }
        if self.structure_yaml_sha_threshold > MAX_STRUCTURE_YAML_SHA_THRESHOLD {
            self.structure_yaml_sha_threshold = DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD;
        }

        self.recent_definition_paths = DefinitionHistory::from_paths(self.recent_definition_paths).paths().to_vec();
        let history = if !self.recent_files.is_empty() {
            FileHistory::from_entries(self.recent_files)
        } else {
            FileHistory::from_paths(self.recent_file_paths)
        };
        self.recent_files = history.entries().to_vec();
        self.recent_file_paths = history.paths();
        if !self.scratchpad.split_ratio.is_finite() || !(MIN_SPLIT_RATIO..=MAX_SPLIT_RATIO).contains(&self.scratchpad.split_ratio) {
            self.scratchpad.split_ratio = DEFAULT_SPLIT_RATIO;
        }
        if let Some(w) = self.scratchpad.split_width
            && (!w.is_finite() || w < 20.0 || w > 10000.0)
        {
            self.scratchpad.split_width = None;
        }
        if !self.scratchpad.panel_width.is_finite() || !(MIN_SCRATCHPAD_PANEL_WIDTH..=MAX_SCRATCHPAD_PANEL_WIDTH).contains(&self.scratchpad.panel_width) {
            self.scratchpad.panel_width = DEFAULT_SCRATCHPAD_PANEL_WIDTH;
        }
        self.diff_html_export.sanitize();
        self.yara = self.yara.sanitized();
        self.dialog_directories = self.dialog_directories.sanitized();
        self
    }
}

/// Returns the path used to persist user settings on this platform.
pub fn settings_path() -> Option<PathBuf> {
    dirs::config_dir().map(|directory| directory.join(APPLICATION_CONFIG_DIRECTORY).join(SETTINGS_FILE_NAME))
}

/// Saves the current application settings in the background.
pub fn save_current(cx: &App) {
    Settings::from_app(cx).save_async(cx);
}

/// Registers a final synchronous save so the latest edit is retained when the
/// application quits before a background save has completed.
pub fn register_quit_handler(cx: &App) {
    cx.on_app_quit(|cx| {
        let settings = Settings::from_app(cx);
        async move {
            let Some(path) = settings_path() else {
                return;
            };

            // If loading settings failed at launch and the user hasn't modified
            // any settings during this session, do not overwrite the existing settings
            // file with default settings on quit.
            if SETTINGS_LOAD_FAILED.load(Ordering::Acquire) && SAVE_GENERATION.load(Ordering::Acquire) == 0 {
                eprintln!(
                    "Skipping overwrite of settings at {} because startup load failed and settings were not modified",
                    path.display()
                );
                return;
            }

            let lock = SAVE_LOCK.get_or_init(|| Mutex::new(()));
            let _guard = lock.lock().expect("settings save lock");
            if let Err(error) = settings.save_to(&path) {
                eprintln!("Failed to save settings to {}: {error}", path.display());
            }
        }
    })
    .detach();
}

/// Errors returned while reading or writing the settings file.
#[derive(Debug)]
pub enum SettingsError {
    Io(std::io::Error),
    Deserialize(toml::de::Error),
    Serialize(toml::ser::Error),
}

impl Display for SettingsError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "I/O error: {error}"),
            Self::Deserialize(error) => write!(formatter, "invalid TOML: {error}"),
            Self::Serialize(error) => write!(formatter, "serialization error: {error}"),
        }
    }
}

impl Error for SettingsError {}

impl From<std::io::Error> for SettingsError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<toml::de::Error> for SettingsError {
    fn from(error: toml::de::Error) -> Self {
        Self::Deserialize(error)
    }
}

impl From<toml::ser::Error> for SettingsError {
    fn from(error: toml::ser::Error) -> Self {
        Self::Serialize(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestSettingsFile {
        path: PathBuf,
    }

    impl TestSettingsFile {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock must be after the Unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("xvw-settings-{label}-{}-{nonce}.toml", std::process::id()));
            Self { path }
        }
    }

    impl Drop for TestSettingsFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
        }
    }

    #[test]
    fn settings_round_trip() {
        use crate::core::radix::CategoryColor;

        let file = TestSettingsFile::new("round-trip");
        let settings = Settings {
            appearance: Appearance {
                font_family: "Fira Code".into(),
                font_size: 18.0,
            },
            language: Language::Ja,
            light_theme: "Solarized Light".into(),
            dark_theme: "Tokyo Night".into(),
            theme_mode: ThemeMode::Dark,
            default_encoding: Encoding::Utf16Le,
            default_radix: DisplayRadix::Binary,
            default_group_size: ByteGroupSize::Four,
            default_endianness: ByteOrder::BigEndian,
            bytes_per_row: 24,
            byte_coloring: ByteColoring::Custom,
            byte_category_colors: ByteCategoryColors {
                null: CategoryColor::Muted,
                ascii_printable: CategoryColor::Default,
                ascii_whitespace: CategoryColor::Green,
                ascii_control: CategoryColor::Red,
                non_ascii: CategoryColor::Yellow,
                max: CategoryColor::Magenta,
            },
            structure_yaml_sha_threshold: 64,
            structure_yaml_include_offsets: false,
            hex_case: HexCase::Upper,
            overwrite_delete_behavior: OverwriteDeleteBehavior::ZeroFill,
            show_unsaved_change_markers: true,
            recent_definition_paths: vec![PathBuf::from("definition.ksy")],
            recent_file_paths: vec![PathBuf::from("binary.bin")],
            recent_files: vec![RecentFileEntry::new(PathBuf::from("binary.bin"), None)],
            scratchpad: ScratchpadSettings {
                mode: ScratchpadMode::Split,
                split_ratio: 0.6,
                split_width: Some(240.0),
                panel_width: 380.0,
                last_open_file: Some(PathBuf::from("/tmp/saved_scratch.md")),
            },
            diff_html_export: DiffHtmlExportSettings {
                scope: crate::core::diff_export::DiffHtmlScope::All,
                context_rows: 8,
                max_rows: 25_000,
                layout: crate::core::diff_export::DiffHtmlLayout::Unified,
                theme: crate::core::diff_export::DiffHtmlTheme::Custom("Tokyo Night".to_string()),
                inherit_view_display: false,
                include_text_column: false,
                include_checksums: false,
                include_full_paths: true,
                open_after_export: true,
                interactive: false,
                interactive_navigation: false,
                interactive_view_toggles: false,
                interactive_inspector: false,
            },
            yara: YaraSettings {
                rule_sources: vec![PathBuf::from("/rules/base"), PathBuf::from("/rules/extra.yar")],
                scan_timeout_secs: 60,
                max_matches_per_pattern: 500,
                relaxed_re_syntax: false,
                inject_file_ext_vars: false,
                disk_cache_max_mb: 512,
            },
            dialog_directories: DialogDirectories {
                binary: Some(PathBuf::from("/tmp/bins")),
                ksy: Some(PathBuf::from("/tmp/schemas/ksy")),
                proto: Some(PathBuf::from("/tmp/schemas/proto")),
                folder: Some(PathBuf::from("/tmp/projects")),
            },
        };

        settings.save_to(&file.path).expect("save settings");

        assert_eq!(Settings::load_from(&file.path).expect("load settings"), settings);
    }

    #[test]
    fn legacy_recent_file_paths_migrated() {
        let file = TestSettingsFile::new("legacy");
        fs::write(&file.path, "recent_file_paths = [\"legacy1.bin\", \"legacy2.hex\"]\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.recent_files.len(), 2);
        assert_eq!(settings.recent_files[0].path, PathBuf::from("legacy1.bin"));
        assert_eq!(settings.recent_files[0].format, None);
        assert_eq!(settings.recent_files[1].path, PathBuf::from("legacy2.hex"));
        assert_eq!(settings.recent_files[1].format, None);
    }

    #[test]
    fn recent_files_with_format_round_trip() {
        let file = TestSettingsFile::new("format-round-trip");
        let settings = Settings {
            recent_files: vec![
                RecentFileEntry::new(PathBuf::from("firmware.hex"), Some(crate::core::format::FileFormat::IntelHex)),
                RecentFileEntry::new(PathBuf::from("firmware.srec"), Some(crate::core::format::FileFormat::MotorolaSrec)),
                RecentFileEntry::new(PathBuf::from("data.bin"), Some(crate::core::format::FileFormat::Binary)),
            ],
            ..Settings::default()
        }
        .sanitized();

        settings.save_to(&file.path).expect("save settings");
        let loaded = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(loaded.recent_files, settings.recent_files);
        assert_eq!(loaded.recent_file_paths, settings.recent_file_paths);
    }

    #[test]
    fn recent_history_settings_keep_ten_entries() {
        let file = TestSettingsFile::new("recent-ten");
        let entries: Vec<RecentFileEntry> = (0..12)
            .map(|i| RecentFileEntry::new(PathBuf::from(format!("file-{i}.bin")), Some(crate::core::format::FileFormat::Binary)))
            .collect();
        let definitions: Vec<PathBuf> = (0..12).map(|i| PathBuf::from(format!("def-{i}.ksy"))).collect();

        let settings = Settings {
            recent_files: entries,
            recent_definition_paths: definitions,
            ..Settings::default()
        }
        .sanitized();

        assert_eq!(settings.recent_files.len(), 10);
        assert_eq!(settings.recent_file_paths.len(), 10);
        assert_eq!(settings.recent_definition_paths.len(), 10);
        assert_eq!(settings.recent_files[0].path, PathBuf::from("file-0.bin"));
        assert_eq!(settings.recent_files[9].path, PathBuf::from("file-9.bin"));

        settings.save_to(&file.path).expect("save settings");
        let loaded = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(loaded.recent_files.len(), 10);
        assert_eq!(loaded.recent_definition_paths.len(), 10);
        assert_eq!(loaded.recent_files, settings.recent_files);
    }

    #[test]
    fn missing_values_use_defaults() {
        let file = TestSettingsFile::new("defaults");
        fs::write(&file.path, "[appearance]\nfont_family = \"Fira Code\"\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");

        assert_eq!(settings.appearance.font_family, "Fira Code");
        assert_eq!(settings.appearance.font_size, Appearance::default().font_size);
        assert_eq!(DEFAULT_LIGHT_THEME, "Default Light");
        assert_eq!(DEFAULT_DARK_THEME, "Default Dark");
        assert_eq!(settings.light_theme, DEFAULT_LIGHT_THEME);
        assert_eq!(settings.dark_theme, DEFAULT_DARK_THEME);
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert_eq!(settings.default_encoding, Encoding::default());
        assert_eq!(settings.default_radix, DisplayRadix::default());
        assert_eq!(settings.default_group_size, ByteGroupSize::default());
        assert_eq!(settings.default_endianness, ByteOrder::default());
        assert_eq!(settings.bytes_per_row, DEFAULT_BYTES_PER_ROW);
        assert_eq!(settings.structure_yaml_sha_threshold, DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD);
        assert!(settings.structure_yaml_include_offsets);
        assert_eq!(settings.hex_case, HexCase::Lower);
    }

    #[test]
    fn invalid_appearance_values_are_replaced_with_defaults() {
        let file = TestSettingsFile::new("sanitize");
        fs::write(&file.path, "[appearance]\nfont_family = \"\"\nfont_size = 0.0\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");

        assert_eq!(settings.appearance, Appearance::default());
        assert_eq!(settings.light_theme, DEFAULT_LIGHT_THEME);
        assert_eq!(settings.dark_theme, DEFAULT_DARK_THEME);
        assert_eq!(settings.bytes_per_row, DEFAULT_BYTES_PER_ROW);
    }

    #[test]
    fn invalid_bytes_per_row_is_replaced_with_defaults() {
        let file = TestSettingsFile::new("sanitize-bytes-zero");
        fs::write(&file.path, "bytes_per_row = 0\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.bytes_per_row, DEFAULT_BYTES_PER_ROW);

        let file_max = TestSettingsFile::new("sanitize-bytes-max");
        fs::write(&file_max.path, "bytes_per_row = 255\n").expect("write settings");

        let settings_max = Settings::load_from(&file_max.path).expect("load settings");
        assert_eq!(settings_max.bytes_per_row, MAX_BYTES_PER_ROW);

        let file_high = TestSettingsFile::new("sanitize-bytes-high");
        fs::write(&file_high.path, "bytes_per_row = 256\n").expect("write settings");

        let settings_high = Settings::load_from(&file_high.path).expect("load settings");
        assert_eq!(settings_high.bytes_per_row, DEFAULT_BYTES_PER_ROW);
    }

    #[test]
    fn default_byte_order_alias_supported() {
        let file = TestSettingsFile::new("byte-order-alias");
        fs::write(&file.path, "default_byte_order = \"BigEndian\"\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.default_endianness, ByteOrder::BigEndian);
    }

    #[test]
    fn structure_yaml_sha_threshold_alias_supported() {
        let file = TestSettingsFile::new("yaml-sha-alias");
        fs::write(&file.path, "structure_yaml_sha256_threshold = 48\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.structure_yaml_sha_threshold, 48);
    }

    #[test]
    fn invalid_structure_yaml_sha_threshold_is_replaced_with_defaults() {
        let file = TestSettingsFile::new("sanitize-yaml-sha-high");
        fs::write(&file.path, "structure_yaml_sha_threshold = 20000000\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.structure_yaml_sha_threshold, DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD);
    }

    #[test]
    fn structure_yaml_include_offsets_setting_supported() {
        let file = TestSettingsFile::new("yaml-include-offsets");
        fs::write(&file.path, "structure_yaml_include_offsets = false\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert!(!settings.structure_yaml_include_offsets);
    }

    #[test]
    fn scratchpad_settings_toml_round_trip() {
        let file = TestSettingsFile::new("scratchpad-round-trip");
        let toml_str = r#"
[scratchpad]
mode = "split"
split_ratio = 0.65
split_width = 220.0
panel_width = 420.0
last_open_file = "/tmp/test_scratch.md"
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.scratchpad.mode, ScratchpadMode::Split);
        assert!((settings.scratchpad.split_ratio - 0.65).abs() < 1e-5);
        assert_eq!(settings.scratchpad.split_width, Some(220.0));
        assert_eq!(settings.scratchpad.panel_width, 420.0);
        assert_eq!(settings.scratchpad.last_open_file, Some(PathBuf::from("/tmp/test_scratch.md")));
    }

    #[test]
    fn scratchpad_settings_legacy_alias_and_mutation() {
        let file = TestSettingsFile::new("scratchpad-alias");
        let toml_str = r#"
[scratchpad]
last_mode = "preview"
right_panel_width = 380.0
last_opened_file = "/tmp/old_scratch.md"
"#;
        fs::write(&file.path, toml_str).expect("write settings");
        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.scratchpad.mode, ScratchpadMode::Preview);
        assert_eq!(settings.scratchpad.panel_width, 380.0);
        assert_eq!(settings.scratchpad.last_open_file, Some(PathBuf::from("/tmp/old_scratch.md")));

        let mut sp = ScratchpadSettings::default();
        assert_eq!(sp.mode, ScratchpadMode::Edit);
        assert_eq!(sp.split_ratio, DEFAULT_SPLIT_RATIO);
        assert_eq!(sp.split_width, None);
        assert_eq!(sp.panel_width, DEFAULT_SCRATCHPAD_PANEL_WIDTH);
        assert_eq!(sp.last_open_file, None);

        sp.set_mode(ScratchpadMode::Split);
        assert_eq!(sp.mode, ScratchpadMode::Split);

        sp.set_split_ratio(0.72, Some(250.0));
        assert!((sp.split_ratio - 0.72).abs() < 1e-5);
        assert_eq!(sp.split_width, Some(250.0));

        sp.set_panel_width(500.0);
        assert_eq!(sp.panel_width, 500.0);

        sp.set_last_open_file(Some(PathBuf::from("/tmp/another.md")));
        assert_eq!(sp.last_open_file, Some(PathBuf::from("/tmp/another.md")));
    }

    #[test]
    fn scratchpad_invalid_values_sanitized() {
        let file = TestSettingsFile::new("scratchpad-sanitize");
        let toml_str = r#"
[scratchpad]
split_ratio = 999.0
split_width = -100.0
panel_width = 99999.0
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.scratchpad.split_ratio, DEFAULT_SPLIT_RATIO);
        assert_eq!(settings.scratchpad.split_width, None);
        assert_eq!(settings.scratchpad.panel_width, DEFAULT_SCRATCHPAD_PANEL_WIDTH);
    }

    #[test]
    fn byte_coloring_setting_round_trip() {
        let file = TestSettingsFile::new("byte-coloring");
        fs::write(&file.path, "byte_coloring = \"uniform\"\n").expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.byte_coloring, ByteColoring::Uniform);
        assert_eq!(settings.byte_category_colors, ByteColoring::Uniform.colors().unwrap());

        let file_padding = TestSettingsFile::new("byte-coloring-padding");
        fs::write(&file_padding.path, "byte_coloring = \"dim_padding\"\n").expect("write settings");

        let settings_padding = Settings::load_from(&file_padding.path).expect("load settings");
        assert_eq!(settings_padding.byte_coloring, ByteColoring::DimPadding);
        assert_eq!(settings_padding.byte_category_colors, ByteColoring::DimPadding.colors().unwrap());

        let file_category = TestSettingsFile::new("byte-coloring-category");
        fs::write(&file_category.path, "byte_coloring = \"category\"\n").expect("write settings");

        let settings_category = Settings::load_from(&file_category.path).expect("load settings");
        assert_eq!(settings_category.byte_coloring, ByteColoring::Category);
        assert_eq!(settings_category.byte_category_colors, ByteColoring::Category.colors().unwrap());

        let file_dim_zero = TestSettingsFile::new("byte-coloring-dim-zero");
        fs::write(&file_dim_zero.path, "byte_coloring = \"dim_zero\"\n").expect("write settings");

        let settings_dim_zero = Settings::load_from(&file_dim_zero.path).expect("load settings");
        assert_eq!(settings_dim_zero.byte_coloring, ByteColoring::DimZero);
        assert_eq!(settings_dim_zero.byte_category_colors, ByteColoring::DimZero.colors().unwrap());

        let file_default = TestSettingsFile::new("byte-coloring-default");
        fs::write(&file_default.path, "").expect("write settings");

        let settings_default = Settings::load_from(&file_default.path).expect("load settings");
        assert_eq!(settings_default.byte_coloring, ByteColoring::Uniform);
        assert_eq!(settings_default.byte_category_colors, ByteColoring::Uniform.colors().unwrap());
    }

    #[test]
    fn byte_category_colors_setting_round_trip() {
        use crate::core::radix::CategoryColor;

        let file = TestSettingsFile::new("category-colors");
        let toml_str = r#"
[byte_category_colors]
null = "muted"
ascii_printable = "default"
ascii_whitespace = "green"
ascii_control = "red"
non_ascii = "yellow"
max = "magenta"
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(settings.byte_coloring, ByteColoring::Custom);
        assert_eq!(settings.byte_category_colors.null, CategoryColor::Muted);
        assert_eq!(settings.byte_category_colors.ascii_printable, CategoryColor::Default);
        assert_eq!(settings.byte_category_colors.ascii_whitespace, CategoryColor::Green);
        assert_eq!(settings.byte_category_colors.ascii_control, CategoryColor::Red);
        assert_eq!(settings.byte_category_colors.non_ascii, CategoryColor::Yellow);
        assert_eq!(settings.byte_category_colors.max, CategoryColor::Magenta);

        let file_default = TestSettingsFile::new("category-colors-default");
        fs::write(&file_default.path, "").expect("write settings");

        let settings_default = Settings::load_from(&file_default.path).expect("load settings");
        assert_eq!(settings_default.byte_coloring, ByteColoring::Uniform);
        assert_eq!(settings_default.byte_category_colors, ByteCategoryColors::default());
    }

    #[test]
    fn byte_coloring_unknown_variant_falls_back_without_losing_settings() {
        let file = TestSettingsFile::new("unknown-coloring");
        let toml_str = r#"
light_theme = "Solarized Light"
dark_theme = "Nord"
bytes_per_row = 24
byte_coloring = "ascii_printable"

[appearance]
font_family = "MyCustomFont"
font_size = 16.0
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings with unknown coloring");
        assert_eq!(settings.byte_coloring, ByteColoring::Uniform);
        assert_eq!(settings.light_theme, "Solarized Light");
        assert_eq!(settings.dark_theme, "Nord");
        assert_eq!(settings.bytes_per_row, 24);
        assert_eq!(settings.appearance.font_family, "MyCustomFont");
        assert_eq!(settings.appearance.font_size, 16.0);
    }

    #[test]
    fn enum_fields_unknown_variant_fallback_without_losing_settings() {
        let file = TestSettingsFile::new("unknown-enums");
        let toml_str = r#"
light_theme = "Gruvbox Light"
theme_mode = "HighContrast"
default_radix = "Trinary"
default_group_size = "Sixteen"
default_byte_order = "MiddleEndian"
default_encoding = "EBCDIC"

[scratchpad]
mode = "diagram"
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings with unknown enums");
        assert_eq!(settings.light_theme, "Gruvbox Light");
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert_eq!(settings.default_radix, DisplayRadix::Hexadecimal);
        assert_eq!(settings.default_group_size, ByteGroupSize::One);
        assert_eq!(settings.default_endianness, ByteOrder::LittleEndian);
        assert_eq!(settings.default_encoding, Encoding::Ascii);
        assert_eq!(settings.scratchpad.mode, ScratchpadMode::Edit);
    }

    #[test]
    fn category_colors_unknown_values_fallback() {
        use crate::core::radix::CategoryColor;

        let file = TestSettingsFile::new("unknown-category-colors");
        let toml_str = r#"
light_theme = "Tokyo Night Light"

[byte_category_colors]
null = "rainbow"
ascii_printable = "red"
non_ascii = "ultraviolet"
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings with unknown category colors");
        assert_eq!(settings.light_theme, "Tokyo Night Light");
        assert_eq!(settings.byte_category_colors.null, CategoryColor::Default);
        assert_eq!(settings.byte_category_colors.ascii_printable, CategoryColor::Red);
        assert_eq!(settings.byte_category_colors.non_ascii, CategoryColor::Default);
    }

    #[test]
    fn invalid_field_types_fallback_to_defaults() {
        let file = TestSettingsFile::new("invalid-types");
        let toml_str = r#"
light_theme = "Solarized"
bytes_per_row = "not_a_number"
structure_yaml_sha_threshold = true
structure_yaml_include_offsets = "yes"
show_unsaved_change_markers = "yes"

[scratchpad]
split_ratio = "half"
panel_width = "wide"
"#;
        fs::write(&file.path, toml_str).expect("write settings");

        let settings = Settings::load_from(&file.path).expect("load settings with invalid types");
        assert_eq!(settings.light_theme, "Solarized");
        assert_eq!(settings.bytes_per_row, DEFAULT_BYTES_PER_ROW);
        assert_eq!(settings.structure_yaml_sha_threshold, DEFAULT_STRUCTURE_YAML_SHA_THRESHOLD);
        assert_eq!(settings.structure_yaml_include_offsets, DEFAULT_STRUCTURE_YAML_INCLUDE_OFFSETS);
        assert_eq!(settings.show_unsaved_change_markers, DEFAULT_SHOW_UNSAVED_CHANGE_MARKERS);
        assert_eq!(settings.scratchpad.split_ratio, DEFAULT_SPLIT_RATIO);
        assert_eq!(settings.scratchpad.panel_width, DEFAULT_SCRATCHPAD_PANEL_WIDTH);
    }

    #[test]
    fn backup_corrupted_settings_creates_backup_file() {
        let file = TestSettingsFile::new("corrupted");
        fs::write(&file.path, "this is not valid toml = [[{\n").expect("write corrupt settings");

        let backup_path = file.path.with_extension("toml.bak");
        let _ = fs::remove_file(&backup_path);

        backup_corrupted_settings(&file.path);
        assert!(backup_path.exists());
        let backup_content = fs::read_to_string(&backup_path).expect("read backup");
        assert_eq!(backup_content, "this is not valid toml = [[{\n");

        let _ = fs::remove_file(&backup_path);
    }

    #[test]
    fn overwrite_delete_behavior_persists_and_falls_back_on_invalid() {
        let file = TestSettingsFile::new("overwrite-delete");
        let mut settings = Settings::default();
        assert_eq!(settings.overwrite_delete_behavior, OverwriteDeleteBehavior::DeleteBytes);

        settings.overwrite_delete_behavior = OverwriteDeleteBehavior::ZeroFill;
        settings.save_to(&file.path).expect("save settings");
        let loaded = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(loaded.overwrite_delete_behavior, OverwriteDeleteBehavior::ZeroFill);

        settings.overwrite_delete_behavior = OverwriteDeleteBehavior::DeleteBytes;
        settings.save_to(&file.path).expect("save settings");
        let loaded_delete = Settings::load_from(&file.path).expect("load settings");
        assert_eq!(loaded_delete.overwrite_delete_behavior, OverwriteDeleteBehavior::DeleteBytes);

        fs::write(&file.path, "overwrite_delete_behavior = \"UnknownMode\"\n").expect("write invalid behavior");
        let fallback = Settings::load_from(&file.path).expect("load fallback settings");
        assert_eq!(fallback.overwrite_delete_behavior, OverwriteDeleteBehavior::DeleteBytes);
    }

    #[test]
    fn show_unsaved_change_markers_defaults_true_and_roundtrips() {
        let file = TestSettingsFile::new("unsaved-change-markers");
        let mut settings = Settings::default();
        assert!(settings.show_unsaved_change_markers);

        settings.show_unsaved_change_markers = false;
        settings.save_to(&file.path).expect("save settings");
        let loaded = Settings::load_from(&file.path).expect("load settings");
        assert!(!loaded.show_unsaved_change_markers);

        settings.show_unsaved_change_markers = true;
        settings.save_to(&file.path).expect("save settings");
        let loaded_true = Settings::load_from(&file.path).expect("load settings");
        assert!(loaded_true.show_unsaved_change_markers);
    }

    #[test]
    fn diff_html_export_defaults_partial_and_invalid_fallback() {
        use crate::core::diff_export::{DEFAULT_DIFF_HTML_CONTEXT_ROWS, DEFAULT_DIFF_HTML_MAX_ROWS, DiffHtmlLayout, DiffHtmlScope, DiffHtmlTheme};

        let defaults = Settings::default().diff_html_export;
        assert_eq!(defaults.scope, DiffHtmlScope::Context);
        assert_eq!(defaults.context_rows, DEFAULT_DIFF_HTML_CONTEXT_ROWS);
        assert_eq!(defaults.max_rows, DEFAULT_DIFF_HTML_MAX_ROWS);
        assert_eq!(defaults.layout, DiffHtmlLayout::SideBySide);
        assert_eq!(defaults.theme, DiffHtmlTheme::FollowApp);
        assert!(defaults.inherit_view_display);
        assert!(defaults.include_text_column);
        assert!(defaults.include_checksums);
        assert!(!defaults.include_full_paths);
        assert!(!defaults.open_after_export);
        assert!(defaults.interactive);
        assert!(defaults.interactive_navigation);
        assert!(defaults.interactive_view_toggles);
        assert!(defaults.interactive_inspector);

        // Partial table preserves defaults (especially true defaults!) and supports custom theme names
        let partial = TestSettingsFile::new("diff-html-partial");
        fs::write(
            &partial.path,
            r#"
[diff_html_export]
layout = "unified"
theme = "Tokyo Night"
include_full_paths = true
interactive_inspector = false
"#,
        )
        .expect("write partial settings");
        let loaded_partial = Settings::load_from(&partial.path).expect("load partial");
        assert_eq!(loaded_partial.diff_html_export.layout, DiffHtmlLayout::Unified);
        assert_eq!(loaded_partial.diff_html_export.theme, DiffHtmlTheme::Custom("Tokyo Night".to_string()));
        assert!(loaded_partial.diff_html_export.include_full_paths);
        assert!(!loaded_partial.diff_html_export.interactive_inspector);
        assert!(loaded_partial.diff_html_export.interactive);
        assert!(loaded_partial.diff_html_export.interactive_navigation);
        assert!(loaded_partial.diff_html_export.include_checksums);
        assert_eq!(loaded_partial.diff_html_export.context_rows, DEFAULT_DIFF_HTML_CONTEXT_ROWS);

        // Legacy theme values ("auto" / "light" / "dark") map cleanly
        assert_eq!(DiffHtmlTheme::from_setting_str("auto"), DiffHtmlTheme::FollowApp);
        assert_eq!(DiffHtmlTheme::from_setting_str("light"), DiffHtmlTheme::Custom("Default Light".to_string()));
        assert_eq!(DiffHtmlTheme::from_setting_str("dark"), DiffHtmlTheme::Custom("Default Dark".to_string()));

        // Invalid fields / out-of-range numbers fall back cleanly without breaking Settings::load_from
        let invalid = TestSettingsFile::new("diff-html-invalid");
        fs::write(
            &invalid.path,
            r#"
light_theme = "Nord Light"

[diff_html_export]
scope = "unknown-scope"
layout = 123
theme = 123
context_rows = 999
max_rows = 99999999
interactive = "yes"
include_checksums = "nope"
"#,
        )
        .expect("write invalid diff_html_export settings");
        let loaded_invalid = Settings::load_from(&invalid.path).expect("load invalid with fallback");
        assert_eq!(loaded_invalid.light_theme, "Nord Light");
        assert_eq!(loaded_invalid.diff_html_export, DiffHtmlExportSettings::default());
    }

    #[test]
    fn language_setting_persists_and_falls_back_on_invalid() {
        let file = TestSettingsFile::new("language");
        assert_eq!(Settings::default().language, Language::System);

        for lang in Language::ALL {
            let settings = Settings {
                language: *lang,
                ..Settings::default()
            };
            settings.save_to(&file.path).expect("save settings");
            let loaded = Settings::load_from(&file.path).expect("load settings");
            assert_eq!(loaded.language, *lang);
        }

        fs::write(&file.path, "language = \"klingon\"\n").expect("write invalid language");
        let fallback = Settings::load_from(&file.path).expect("load fallback settings");
        assert_eq!(fallback.language, Language::System);
    }

    #[test]
    fn yara_settings_persist_and_fall_back_on_invalid() {
        let file = TestSettingsFile::new("yara-roundtrip");
        let settings = Settings {
            yara: YaraSettings {
                rule_sources: vec![PathBuf::from("/rules/core"), PathBuf::from("/rules/custom.yar")],
                scan_timeout_secs: 45,
                max_matches_per_pattern: 250,
                relaxed_re_syntax: false,
                inject_file_ext_vars: false,
                disk_cache_max_mb: 128,
            },
            ..Settings::default()
        };
        settings.save_to(&file.path).expect("save yara settings");
        let loaded = Settings::load_from(&file.path).expect("load yara settings");
        assert_eq!(loaded.yara, settings.yara);

        let invalid = TestSettingsFile::new("yara-invalid");
        fs::write(
            &invalid.path,
            r#"
light_theme = "Nord Light"

[yara]
rule_sources = ["/rules/ok", 123, "", "/rules/ok"]
scan_timeout_secs = 99999
max_matches_per_pattern = 0
relaxed_re_syntax = "nope"
inject_file_ext_vars = 42
disk_cache_max_mb = 99999
"#,
        )
        .expect("write invalid yara settings");
        let loaded_invalid = Settings::load_from(&invalid.path).expect("load invalid yara with fallback");
        assert_eq!(loaded_invalid.light_theme, "Nord Light");
        assert_eq!(loaded_invalid.yara.rule_sources, vec![PathBuf::from("/rules/ok")]);
        assert_eq!(loaded_invalid.yara.scan_timeout_secs, crate::core::yara::MAX_YARA_SCAN_TIMEOUT_SECS);
        assert_eq!(loaded_invalid.yara.max_matches_per_pattern, crate::core::yara::MIN_YARA_MAX_MATCHES_PER_PATTERN);
        assert!(loaded_invalid.yara.relaxed_re_syntax);
        assert!(loaded_invalid.yara.inject_file_ext_vars);
        assert_eq!(loaded_invalid.yara.disk_cache_max_mb, crate::core::yara::MAX_YARA_DISK_CACHE_MAX_MB);
    }

    struct TestTempDir {
        path: PathBuf,
    }

    impl TestTempDir {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock must be after the Unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("xvw-dialog-dir-{label}-{}-{nonce}", std::process::id()));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn dialog_directories_record_independently() {
        let mut dirs = DialogDirectories::default();

        assert!(dirs.record_file_path(DialogDirectoryKind::Binary, Path::new("/a/bin/firmware.bin")));
        assert_eq!(dirs.get(DialogDirectoryKind::Binary), Some(Path::new("/a/bin")));
        assert_eq!(dirs.get(DialogDirectoryKind::Ksy), None);
        assert_eq!(dirs.get(DialogDirectoryKind::Proto), None);
        assert_eq!(dirs.get(DialogDirectoryKind::Folder), None);

        assert!(dirs.record_file_path(DialogDirectoryKind::Ksy, Path::new("/b/ksy/elf.ksy")));
        assert!(dirs.record_file_path(DialogDirectoryKind::Proto, Path::new("/c/proto/msg.proto")));
        assert!(dirs.record_directory_path(DialogDirectoryKind::Folder, Path::new("/d/projects/sample")));
        assert_eq!(dirs.get(DialogDirectoryKind::Binary), Some(Path::new("/a/bin")));
        assert_eq!(dirs.get(DialogDirectoryKind::Ksy), Some(Path::new("/b/ksy")));
        assert_eq!(dirs.get(DialogDirectoryKind::Proto), Some(Path::new("/c/proto")));
        assert_eq!(dirs.get(DialogDirectoryKind::Folder), Some(Path::new("/d/projects/sample")));

        // Same directory reports unchanged.
        assert!(!dirs.record_file_path(DialogDirectoryKind::Binary, Path::new("/a/bin/other.bin")));
        assert!(!dirs.record_file_path(DialogDirectoryKind::Ksy, Path::new("/b/ksy/other.yaml")));
        assert!(!dirs.record_file_path(DialogDirectoryKind::Proto, Path::new("/c/proto/other.proto")));
        assert!(!dirs.record_directory_path(DialogDirectoryKind::Folder, Path::new("/d/projects/sample")));

        // Empty or filename-only paths have no usable parent (or directory).
        assert!(!dirs.record_file_path(DialogDirectoryKind::Binary, Path::new("")));
        assert!(!dirs.record_file_path(DialogDirectoryKind::Ksy, Path::new("relative_only.ksy")));
        assert!(!dirs.record_file_path(DialogDirectoryKind::Proto, Path::new("relative_only.proto")));
        assert!(!dirs.record_directory_path(DialogDirectoryKind::Folder, Path::new("")));
        assert_eq!(dirs.get(DialogDirectoryKind::Binary), Some(Path::new("/a/bin")));
        assert_eq!(dirs.get(DialogDirectoryKind::Ksy), Some(Path::new("/b/ksy")));
        assert_eq!(dirs.get(DialogDirectoryKind::Proto), Some(Path::new("/c/proto")));
        assert_eq!(dirs.get(DialogDirectoryKind::Folder), Some(Path::new("/d/projects/sample")));
    }

    #[test]
    fn dialog_directories_toml_round_trip_sanitize_and_fallback() {
        let file = TestSettingsFile::new("dialog-dirs-roundtrip");
        let settings = Settings {
            dialog_directories: DialogDirectories {
                binary: Some(PathBuf::from("/data/bins")),
                ksy: Some(PathBuf::from("/data/ksy")),
                proto: Some(PathBuf::from("/data/proto")),
                folder: Some(PathBuf::from("/data/projects")),
            },
            ..Settings::default()
        };
        settings.save_to(&file.path).expect("save dialog directories");
        let loaded = Settings::load_from(&file.path).expect("load dialog directories");
        assert_eq!(loaded.dialog_directories, settings.dialog_directories);

        // Empty paths are normalized to None on sanitize / set / load.
        let mut dirs = DialogDirectories {
            binary: Some(PathBuf::new()),
            ksy: Some(PathBuf::from("/kept/ksy")),
            proto: Some(PathBuf::new()),
            folder: Some(PathBuf::new()),
        };
        dirs = dirs.sanitized();
        assert_eq!(dirs.binary, None);
        assert_eq!(dirs.ksy, Some(PathBuf::from("/kept/ksy")));
        assert_eq!(dirs.proto, None);
        assert_eq!(dirs.folder, None);
        dirs.set(DialogDirectoryKind::Ksy, Some(PathBuf::new()));
        assert_eq!(dirs.ksy, None);

        // Invalid field types fall back individually without losing valid entries.
        let invalid_fields = TestSettingsFile::new("dialog-dirs-invalid-fields");
        fs::write(
            &invalid_fields.path,
            r#"
[dialog_directories]
binary = 12345
ksy = "/valid/ksy"
proto = ["not", "a", "path"]
folder = false
"#,
        )
        .expect("write invalid field types");
        let loaded_fields = Settings::load_from(&invalid_fields.path).expect("load invalid fields");
        assert_eq!(loaded_fields.dialog_directories.binary, None);
        assert_eq!(loaded_fields.dialog_directories.ksy, Some(PathBuf::from("/valid/ksy")));
        assert_eq!(loaded_fields.dialog_directories.proto, None);
        assert_eq!(loaded_fields.dialog_directories.folder, None);

        // Corrupted section value falls back to default without breaking other settings.
        let corrupted = TestSettingsFile::new("dialog-dirs-corrupted");
        fs::write(
            &corrupted.path,
            r#"
light_theme = "Nord Light"
dialog_directories = "not-a-table"
"#,
        )
        .expect("write corrupted dialog_directories");
        let loaded_corrupted = Settings::load_from(&corrupted.path).expect("load corrupted dialog_directories");
        assert_eq!(loaded_corrupted.light_theme, "Nord Light");
        assert_eq!(loaded_corrupted.dialog_directories, DialogDirectories::default());
    }

    #[test]
    fn dialog_directories_resolve_existing_ancestor_and_history_fallback() {
        let root = TestTempDir::new("resolve");
        let saved_bin = root.path.join("saved_bin");
        let saved_ksy = root.path.join("saved_ksy");
        let saved_proto = root.path.join("saved_proto");
        let saved_folder = root.path.join("saved_folder");
        let history_bin_dir = root.path.join("history_bin");
        let history_ksy_dir = root.path.join("history_ksy");
        let nested_removed = root.path.join("existing_parent").join("removed_a").join("removed_b");
        let existing_parent = root.path.join("existing_parent");

        fs::create_dir_all(&saved_bin).expect("create saved_bin");
        fs::create_dir_all(&saved_ksy).expect("create saved_ksy");
        fs::create_dir_all(&saved_proto).expect("create saved_proto");
        fs::create_dir_all(&saved_folder).expect("create saved_folder");
        fs::create_dir_all(&history_bin_dir).expect("create history_bin_dir");
        fs::create_dir_all(&history_ksy_dir).expect("create history_ksy_dir");
        fs::create_dir_all(&existing_parent).expect("create existing_parent");

        let history = RecentHistoryState {
            files: FileHistory::from_paths(vec![history_bin_dir.join("recent.bin")]),
            definitions: DefinitionHistory::from_paths(vec![history_ksy_dir.join("recent.ksy")]),
        };

        // Fallback to recent history when saved directories are unset (Proto and Folder have no history).
        let empty = DialogDirectories::default();
        assert_eq!(
            empty.resolve_starting_directory(DialogDirectoryKind::Binary, Some(&history)),
            Some(history_bin_dir.clone())
        );
        assert_eq!(
            empty.resolve_starting_directory(DialogDirectoryKind::Ksy, Some(&history)),
            Some(history_ksy_dir.clone())
        );
        assert_eq!(empty.resolve_starting_directory(DialogDirectoryKind::Proto, Some(&history)), None);
        assert_eq!(empty.resolve_starting_directory(DialogDirectoryKind::Folder, Some(&history)), None);

        // Saved directories take precedence over recent history.
        let saved = DialogDirectories {
            binary: Some(saved_bin.clone()),
            ksy: Some(saved_ksy.clone()),
            proto: Some(saved_proto.clone()),
            folder: Some(saved_folder.clone()),
        };
        assert_eq!(saved.resolve_starting_directory(DialogDirectoryKind::Binary, Some(&history)), Some(saved_bin));
        assert_eq!(saved.resolve_starting_directory(DialogDirectoryKind::Ksy, Some(&history)), Some(saved_ksy));
        assert_eq!(saved.resolve_starting_directory(DialogDirectoryKind::Proto, Some(&history)), Some(saved_proto));
        assert_eq!(
            saved.resolve_starting_directory(DialogDirectoryKind::Folder, Some(&history)),
            Some(saved_folder)
        );

        // Walk up to nearest existing non-root ancestor when a saved subdir was removed.
        let missing_subdir = DialogDirectories {
            binary: Some(nested_removed.clone()),
            ksy: None,
            proto: None,
            folder: Some(nested_removed),
        };
        assert_eq!(
            missing_subdir.resolve_starting_directory(DialogDirectoryKind::Binary, Some(&history)),
            Some(existing_parent.clone())
        );
        assert_eq!(
            missing_subdir.resolve_starting_directory(DialogDirectoryKind::Folder, Some(&history)),
            Some(existing_parent)
        );

        // Do not fall back all the way to filesystem root when the whole path tree is missing.
        let completely_missing = DialogDirectories {
            binary: Some(PathBuf::from("/definitely-missing-xvw-dir-123456/nested")),
            ksy: None,
            proto: None,
            folder: Some(PathBuf::from("/definitely-missing-xvw-dir-123456/nested")),
        };
        assert_eq!(
            completely_missing.resolve_starting_directory(DialogDirectoryKind::Binary, Some(&history)),
            Some(history_bin_dir)
        );
        assert_eq!(completely_missing.resolve_starting_directory(DialogDirectoryKind::Binary, None), None);
        assert_eq!(completely_missing.resolve_starting_directory(DialogDirectoryKind::Folder, Some(&history)), None);
    }
}
