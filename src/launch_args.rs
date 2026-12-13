use std::path::PathBuf;

use crate::core::diff_export::{
    DiffHtmlDisplayConfig, DiffHtmlExportConfig, DiffHtmlExportSettings, DiffHtmlLayout, DiffHtmlScope, DiffHtmlTheme, MAX_DIFF_HTML_CONTEXT_ROWS,
    MAX_DIFF_HTML_MAX_ROWS, current_utc_timestamp, resolve_effective_display,
};
use crate::core::encoding::Encoding;
use crate::core::layout::{MAX_BYTES_PER_ROW, MIN_BYTES_PER_ROW};
use crate::core::radix::ByteOrder;
use crate::settings::Settings;

/// CLI overrides layered on top of persistent [`DiffHtmlExportSettings`] and display settings.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct DiffHtmlCliOverrides {
    pub scope: Option<DiffHtmlScope>,
    pub context_rows: Option<usize>,
    pub max_rows: Option<usize>,
    pub layout: Option<DiffHtmlLayout>,
    pub theme: Option<DiffHtmlTheme>,
    pub inherit_view_display: Option<bool>,
    pub include_text_column: Option<bool>,
    pub include_checksums: Option<bool>,
    pub include_full_paths: Option<bool>,
    pub open_after_export: Option<bool>,
    pub interactive: Option<bool>,
    pub interactive_navigation: Option<bool>,
    pub interactive_view_toggles: Option<bool>,
    pub interactive_inspector: Option<bool>,
    pub encoding: Option<Encoding>,
    pub bytes_per_row: Option<usize>,
}

impl DiffHtmlCliOverrides {
    /// Applies any explicitly supplied CLI flags onto `settings` and sanitizes bounds.
    pub fn apply_to(&self, settings: &mut DiffHtmlExportSettings) {
        if let Some(scope) = self.scope {
            settings.scope = scope;
        }
        if let Some(context_rows) = self.context_rows {
            settings.context_rows = context_rows;
        }
        if let Some(max_rows) = self.max_rows {
            settings.max_rows = max_rows;
        }
        if let Some(layout) = self.layout {
            settings.layout = layout;
        }
        if let Some(ref theme) = self.theme {
            settings.theme = theme.clone();
        }
        if let Some(inherit_view_display) = self.inherit_view_display {
            settings.inherit_view_display = inherit_view_display;
        }
        if let Some(include_text_column) = self.include_text_column {
            settings.include_text_column = include_text_column;
        }
        if let Some(include_checksums) = self.include_checksums {
            settings.include_checksums = include_checksums;
        }
        if let Some(include_full_paths) = self.include_full_paths {
            settings.include_full_paths = include_full_paths;
        }
        if let Some(open_after_export) = self.open_after_export {
            settings.open_after_export = open_after_export;
        }
        if let Some(interactive) = self.interactive {
            settings.interactive = interactive;
        }
        if let Some(interactive_navigation) = self.interactive_navigation {
            settings.interactive_navigation = interactive_navigation;
        }
        if let Some(interactive_view_toggles) = self.interactive_view_toggles {
            settings.interactive_view_toggles = interactive_view_toggles;
        }
        if let Some(interactive_inspector) = self.interactive_inspector {
            settings.interactive_inspector = interactive_inspector;
        }
        settings.sanitize();
    }
}

/// Resolved execution plan for headless CLI diff HTML export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadlessDiffHtmlExportPlan {
    pub left_path: PathBuf,
    pub right_path: PathBuf,
    pub output_path: PathBuf,
    pub config: DiffHtmlExportConfig,
}

/// Application launch options parsed from command line arguments.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct LaunchArgs {
    pub files_to_open: Vec<PathBuf>,
    pub folder_to_open: Option<PathBuf>,
    pub ksy_to_load: Option<PathBuf>,
    pub diff: Option<(PathBuf, PathBuf)>,
    pub panel: Option<String>,
    pub sidebar: Option<bool>,
    pub export_diff_html: Option<PathBuf>,
    pub export_diff_html_flag_seen: bool,
    pub diff_html_overrides: DiffHtmlCliOverrides,
    pub show_help: bool,
    pub cli_errors: Vec<String>,
}

/// Backwards compatibility alias.
pub type CliArgs = LaunchArgs;

fn take_flag_value(
    flag: &str,
    inline_val: Option<&str>,
    iter: &mut std::iter::Peekable<impl Iterator<Item = String>>,
    errors: &mut Vec<String>,
) -> Option<String> {
    let value = if let Some(val) = inline_val { Some(val.to_string()) } else { iter.next() };

    match value {
        Some(val) if !val.is_empty() => Some(val),
        Some(_) => {
            errors.push(format!("{flag} requires a non-empty value"));
            None
        }
        None => {
            errors.push(format!("{flag} requires a value"));
            None
        }
    }
}

impl LaunchArgs {
    /// Parses command line arguments from the current process environment.
    pub fn parse() -> Self {
        Self::parse_from_args(std::env::args().skip(1))
    }

    /// Parses command line arguments from an arbitrary sequence of strings.
    pub fn parse_from_args<I, T>(args: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<String>,
    {
        let mut launch_args = Self::default();
        let mut iter = args.into_iter().map(Into::into).peekable();

        while let Some(arg) = iter.next() {
            let (flag_name, inline_val) = if arg.starts_with("--") {
                match arg.split_once('=') {
                    Some((flag, val)) => (flag, Some(val)),
                    None => (arg.as_str(), None),
                }
            } else {
                (arg.as_str(), None)
            };

            match (flag_name, inline_val) {
                ("-h", None) | ("--help", None) => {
                    launch_args.show_help = true;
                }
                ("--ksy", None) => {
                    if let Some(path) = iter.next() {
                        launch_args.ksy_to_load = Some(PathBuf::from(path));
                    }
                }
                ("--diff", None) => {
                    if let (Some(left), Some(right)) = (iter.next(), iter.next()) {
                        launch_args.diff = Some((PathBuf::from(left), PathBuf::from(right)));
                    } else {
                        launch_args.cli_errors.push("--diff requires two file paths: --diff <left> <right>".to_string());
                    }
                }
                ("--folder", None) => {
                    if let Some(folder) = iter.next() {
                        launch_args.folder_to_open = Some(PathBuf::from(folder));
                    }
                }
                ("--panel", None) => {
                    if let Some(panel) = iter.next() {
                        launch_args.panel = Some(panel);
                    }
                }
                ("--no-sidebar", None) => {
                    launch_args.sidebar = Some(false);
                }
                ("--sidebar", None) => {
                    launch_args.sidebar = Some(true);
                }
                ("--export-html" | "--diff-html", val) => {
                    launch_args.export_diff_html_flag_seen = true;
                    if let Some(path) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        launch_args.export_diff_html = Some(PathBuf::from(path));
                    }
                }
                ("--diff-scope", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        if let Some(scope) = DiffHtmlScope::from_cli_str(&raw) {
                            launch_args.diff_html_overrides.scope = Some(scope);
                        } else {
                            launch_args
                                .cli_errors
                                .push(format!("Invalid value '{raw}' for {flag_name}; expected: context, all"));
                        }
                    }
                }
                ("--diff-context", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        match raw.trim().parse::<usize>() {
                            Ok(n) if n <= MAX_DIFF_HTML_CONTEXT_ROWS => {
                                launch_args.diff_html_overrides.context_rows = Some(n);
                            }
                            _ => {
                                launch_args.cli_errors.push(format!(
                                    "Invalid value '{raw}' for {flag_name}; expected integer 0..={MAX_DIFF_HTML_CONTEXT_ROWS}"
                                ));
                            }
                        }
                    }
                }
                ("--diff-max-rows", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        match raw.trim().parse::<usize>() {
                            Ok(n) if n <= MAX_DIFF_HTML_MAX_ROWS => {
                                launch_args.diff_html_overrides.max_rows = Some(n);
                            }
                            _ => {
                                launch_args.cli_errors.push(format!(
                                    "Invalid value '{raw}' for {flag_name}; expected integer 0..={MAX_DIFF_HTML_MAX_ROWS} (0 disables cap)"
                                ));
                            }
                        }
                    }
                }
                ("--diff-layout", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        if let Some(layout) = DiffHtmlLayout::from_cli_str(&raw) {
                            launch_args.diff_html_overrides.layout = Some(layout);
                        } else {
                            launch_args
                                .cli_errors
                                .push(format!("Invalid value '{raw}' for {flag_name}; expected: side-by-side, unified"));
                        }
                    }
                }
                ("--diff-theme", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        let trimmed = raw.trim();
                        match trimmed.to_ascii_lowercase().as_str() {
                            "follow-app" | "follow" | "app" | "current" | "auto" | "system" => {
                                launch_args.diff_html_overrides.theme = Some(DiffHtmlTheme::FollowApp);
                            }
                            _ => {
                                if let Some(resolved_name) = crate::theme::resolve_embedded_theme_name(trimmed) {
                                    launch_args.diff_html_overrides.theme = Some(DiffHtmlTheme::Custom(resolved_name));
                                } else {
                                    launch_args.cli_errors.push(format!(
                                        "Unknown theme '{raw}' for {flag_name}; use 'follow-app' or an embedded xvw theme (e.g. 'Default Light', 'Default Dark', 'Tokyo Night', 'Catppuccin Mocha')"
                                    ));
                                }
                            }
                        }
                    }
                }
                ("--diff-encoding", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        if let Some(encoding) = Encoding::from_name(&raw) {
                            launch_args.diff_html_overrides.encoding = Some(encoding);
                        } else {
                            launch_args
                                .cli_errors
                                .push(format!("Unknown encoding '{raw}' for {flag_name} (e.g. ascii, utf-8, utf-16le, shift-jis)"));
                        }
                    }
                }
                ("--diff-bytes-per-row", val) => {
                    if let Some(raw) = take_flag_value(flag_name, val, &mut iter, &mut launch_args.cli_errors) {
                        match raw.trim().parse::<usize>() {
                            Ok(n) if (MIN_BYTES_PER_ROW..=MAX_BYTES_PER_ROW).contains(&n) => {
                                launch_args.diff_html_overrides.bytes_per_row = Some(n);
                            }
                            _ => {
                                launch_args.cli_errors.push(format!(
                                    "Invalid value '{raw}' for {flag_name}; expected integer {MIN_BYTES_PER_ROW}..={MAX_BYTES_PER_ROW}"
                                ));
                            }
                        }
                    }
                }
                ("--diff-interactive", None) => launch_args.diff_html_overrides.interactive = Some(true),
                ("--diff-no-interactive", None) => launch_args.diff_html_overrides.interactive = Some(false),
                ("--diff-navigation", None) => launch_args.diff_html_overrides.interactive_navigation = Some(true),
                ("--diff-no-navigation", None) => launch_args.diff_html_overrides.interactive_navigation = Some(false),
                ("--diff-view-toggles", None) => launch_args.diff_html_overrides.interactive_view_toggles = Some(true),
                ("--diff-no-view-toggles", None) => launch_args.diff_html_overrides.interactive_view_toggles = Some(false),
                ("--diff-inspector", None) => launch_args.diff_html_overrides.interactive_inspector = Some(true),
                ("--diff-no-inspector", None) => launch_args.diff_html_overrides.interactive_inspector = Some(false),
                ("--diff-checksums", None) => launch_args.diff_html_overrides.include_checksums = Some(true),
                ("--diff-no-checksums", None) => launch_args.diff_html_overrides.include_checksums = Some(false),
                ("--diff-text", None) => launch_args.diff_html_overrides.include_text_column = Some(true),
                ("--diff-no-text", None) => launch_args.diff_html_overrides.include_text_column = Some(false),
                ("--diff-full-paths", None) => launch_args.diff_html_overrides.include_full_paths = Some(true),
                ("--diff-no-full-paths", None) => launch_args.diff_html_overrides.include_full_paths = Some(false),
                ("--diff-inherit-display", None) => launch_args.diff_html_overrides.inherit_view_display = Some(true),
                ("--diff-standard-hex", None) => launch_args.diff_html_overrides.inherit_view_display = Some(false),
                ("--diff-open", None) => launch_args.diff_html_overrides.open_after_export = Some(true),
                ("--diff-no-open", None) => launch_args.diff_html_overrides.open_after_export = Some(false),
                _ => {
                    if arg.starts_with("--") {
                        eprintln!("xvw: warning: unknown option '{arg}'");
                        continue;
                    }

                    let path = PathBuf::from(arg);
                    if path.is_dir() {
                        launch_args.folder_to_open = Some(path);
                    } else {
                        launch_args.files_to_open.push(path);
                    }
                }
            }
        }

        launch_args
    }

    /// Returns `true` when the CLI invocation requested headless diff HTML export.
    pub fn wants_headless_diff_export(&self) -> bool {
        self.export_diff_html.is_some() || self.export_diff_html_flag_seen
    }

    /// Resolves a complete headless diff HTML export plan by layering CLI flags over `app_settings`.
    pub fn resolve_headless_diff_export(&self, app_settings: &Settings) -> Result<Option<HeadlessDiffHtmlExportPlan>, String> {
        if !self.wants_headless_diff_export() {
            return Ok(None);
        }

        if !self.cli_errors.is_empty() {
            return Err(self.cli_errors.join("\n"));
        }

        let Some(output_path) = self.export_diff_html.clone() else {
            return Err("--export-html requires an output file path".to_string());
        };

        let Some((left_path, right_path)) = self.diff.clone() else {
            return Err("--export-html requires --diff <left> <right>".to_string());
        };

        let mut export_settings = app_settings.diff_html_export.clone();
        self.diff_html_overrides.apply_to(&mut export_settings);
        let palette = crate::theme::resolve_diff_html_palette_headless(&export_settings.theme, app_settings);

        let base_display = DiffHtmlDisplayConfig {
            bytes_per_row: app_settings.bytes_per_row,
            encoding: app_settings.default_encoding,
            radix: app_settings.default_radix,
            group_size: app_settings.default_group_size,
            is_big_endian: app_settings.default_endianness == ByteOrder::BigEndian,
            hex_case: app_settings.hex_case,
        };
        let mut effective_display = resolve_effective_display(base_display, &export_settings);
        if let Some(encoding) = self.diff_html_overrides.encoding {
            effective_display.encoding = encoding;
        }
        if let Some(bytes_per_row) = self.diff_html_overrides.bytes_per_row {
            effective_display.bytes_per_row = bytes_per_row;
        }
        effective_display = effective_display.sanitized();

        Ok(Some(HeadlessDiffHtmlExportPlan {
            left_path,
            right_path,
            output_path,
            config: DiffHtmlExportConfig {
                settings: export_settings,
                display: effective_display,
                palette,
                generated_at_utc: current_utc_timestamp(),
            },
        }))
    }
}

/// Returns human-readable CLI usage documentation for both GUI launch and headless diff HTML export.
pub fn cli_help_text() -> String {
    format!(
        "\
xvw {version} — GPU-accelerated binary hex editor

USAGE:
  xvw [OPTIONS] [FILE...]

GUI LAUNCH OPTIONS:
  --folder <DIR>             Open a folder in the file tree sidebar
  --ksy <FILE.ksy>           Load a Kaitai Struct definition for the opened file
  --diff <LEFT> <RIGHT>      Open two binary files side-by-side in Diff view
  --panel <NAME>             Initial sidebar panel (files, strings, compression, structure, inspector, map, checksum, bookmarks)
  --sidebar / --no-sidebar   Show or hide the left sidebar on launch
  -h, --help                 Show this help message and exit

HEADLESS DIFF HTML EXPORT OPTIONS:
  --diff <LEFT> <RIGHT> --export-html <OUT.html>
                             Export a self-contained HTML diff report without launching the GUI
  --diff-html <OUT.html>     Alias for --export-html
  --diff-scope <SCOPE>       Row scope: context | all (default from settings)
  --diff-context <N>         Context rows around changes (0..={MAX_DIFF_HTML_CONTEXT_ROWS})
  --diff-max-rows <N>        Maximum exported rows (0..={MAX_DIFF_HTML_MAX_ROWS}; 0 = unlimited)
  --diff-layout <LAYOUT>     Initial layout: side-by-side | unified
  --diff-theme <THEME>       Color theme: follow-app | <xvw theme name> (e.g. \"Tokyo Night\", \"Default Light\")
  --diff-encoding <NAME>     Override text column encoding (e.g. ascii, utf-8, utf-16le, shift-jis)
  --diff-bytes-per-row <N>   Override bytes per row ({MIN_BYTES_PER_ROW}..={MAX_BYTES_PER_ROW})
  --diff-interactive / --diff-no-interactive
                             Enable or strip all embedded JavaScript (pure static HTML)
  --diff-navigation / --diff-no-navigation
                             Toggle diff chunk jump navigation & keyboard shortcuts
  --diff-view-toggles / --diff-no-view-toggles
                             Toggle HTML toolbar layout switcher (Side-by-Side / Unified)
  --diff-inspector / --diff-no-inspector
                             Toggle click-to-inspect byte/offset/chunk tooltip
  --diff-checksums / --diff-no-checksums
                             Include or omit SHA-256 and CRC32 digests in report header
  --diff-text / --diff-no-text
                             Include or omit decoded text column
  --diff-full-paths / --diff-no-full-paths
                             Include or omit full filesystem paths in metadata
  --diff-inherit-display / --diff-standard-hex
                             Inherit settings display options vs. standard 16-byte ASCII hex
  --diff-open / --diff-no-open
                             Open exported HTML in the system browser after generation

EXAMPLES:
  xvw --diff original.bin patched.bin --export-html diff.html
  xvw --diff a.bin b.bin --export-html report.html --diff-layout unified --diff-theme \"Tokyo Night\" --diff-no-interactive
",
        version = env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::layout::DEFAULT_BYTES_PER_ROW;
    use crate::core::radix::{ByteGroupSize, DisplayRadix, HexCase};

    #[test]
    fn test_parse_flags() {
        let args = LaunchArgs::parse_from_args(["--sidebar", "--panel", "inspector"]);
        assert_eq!(args.sidebar, Some(true));
        assert_eq!(args.panel.as_deref(), Some("inspector"));
    }

    #[test]
    fn test_parse_diff() {
        let args = LaunchArgs::parse_from_args(["--diff", "file_a.bin", "file_b.bin"]);
        assert_eq!(args.diff, Some((PathBuf::from("file_a.bin"), PathBuf::from("file_b.bin"))));
    }

    #[test]
    fn test_parse_ksy() {
        let args = LaunchArgs::parse_from_args(["--ksy", "format.ksy", "sample.bin"]);
        assert_eq!(args.ksy_to_load, Some(PathBuf::from("format.ksy")));
        assert_eq!(args.files_to_open, vec![PathBuf::from("sample.bin")]);
    }

    #[test]
    fn test_unknown_option_ignored_instead_of_treated_as_file() {
        let args = LaunchArgs::parse_from_args(["--unknown-option", "real_file.bin"]);
        assert_eq!(args.files_to_open, vec![PathBuf::from("real_file.bin")]);
    }

    #[test]
    fn test_parse_help_flag() {
        assert!(LaunchArgs::parse_from_args(["--help"]).show_help);
        assert!(LaunchArgs::parse_from_args(["-h"]).show_help);
        assert!(cli_help_text().contains("--export-html"));
        assert!(cli_help_text().contains("--diff"));
        assert!(cli_help_text().contains("--diff-no-interactive"));
    }

    #[test]
    fn test_parse_diff_html_export_all_flags_space_and_equals() {
        let args = LaunchArgs::parse_from_args([
            "--diff",
            "left.bin",
            "right.bin",
            "--export-html",
            "report.html",
            "--diff-scope",
            "all",
            "--diff-context=12",
            "--diff-max-rows",
            "5000",
            "--diff-layout=unified",
            "--diff-theme",
            "dark",
            "--diff-encoding=utf-8",
            "--diff-bytes-per-row",
            "8",
            "--diff-no-interactive",
            "--diff-no-navigation",
            "--diff-no-view-toggles",
            "--diff-no-inspector",
            "--diff-no-checksums",
            "--diff-no-text",
            "--diff-full-paths",
            "--diff-standard-hex",
            "--diff-open",
        ]);

        assert!(args.cli_errors.is_empty(), "unexpected errors: {:?}", args.cli_errors);
        assert!(args.wants_headless_diff_export());
        assert_eq!(args.diff, Some((PathBuf::from("left.bin"), PathBuf::from("right.bin"))));
        assert_eq!(args.export_diff_html, Some(PathBuf::from("report.html")));
        assert_eq!(args.diff_html_overrides.scope, Some(DiffHtmlScope::All));
        assert_eq!(args.diff_html_overrides.context_rows, Some(12));
        assert_eq!(args.diff_html_overrides.max_rows, Some(5000));
        assert_eq!(args.diff_html_overrides.layout, Some(DiffHtmlLayout::Unified));
        assert_eq!(args.diff_html_overrides.theme, Some(DiffHtmlTheme::Custom("Default Dark".to_string())));
        assert_eq!(args.diff_html_overrides.encoding, Some(Encoding::Utf8));
        assert_eq!(args.diff_html_overrides.bytes_per_row, Some(8));
        assert_eq!(args.diff_html_overrides.interactive, Some(false));
        assert_eq!(args.diff_html_overrides.interactive_navigation, Some(false));
        assert_eq!(args.diff_html_overrides.interactive_view_toggles, Some(false));
        assert_eq!(args.diff_html_overrides.interactive_inspector, Some(false));
        assert_eq!(args.diff_html_overrides.include_checksums, Some(false));
        assert_eq!(args.diff_html_overrides.include_text_column, Some(false));
        assert_eq!(args.diff_html_overrides.include_full_paths, Some(true));
        assert_eq!(args.diff_html_overrides.inherit_view_display, Some(false));
        assert_eq!(args.diff_html_overrides.open_after_export, Some(true));

        let toggled_on = LaunchArgs::parse_from_args([
            "--diff",
            "a.bin",
            "b.bin",
            "--diff-html=out.html",
            "--diff-theme=tokyo night",
            "--diff-interactive",
            "--diff-navigation",
            "--diff-view-toggles",
            "--diff-inspector",
            "--diff-checksums",
            "--diff-text",
            "--diff-no-full-paths",
            "--diff-inherit-display",
            "--diff-no-open",
        ]);
        assert!(toggled_on.cli_errors.is_empty());
        assert_eq!(toggled_on.export_diff_html, Some(PathBuf::from("out.html")));
        assert_eq!(toggled_on.diff_html_overrides.theme, Some(DiffHtmlTheme::Custom("Tokyo Night".to_string())));
        assert_eq!(toggled_on.diff_html_overrides.interactive, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.interactive_navigation, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.interactive_view_toggles, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.interactive_inspector, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.include_checksums, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.include_text_column, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.include_full_paths, Some(false));
        assert_eq!(toggled_on.diff_html_overrides.inherit_view_display, Some(true));
        assert_eq!(toggled_on.diff_html_overrides.open_after_export, Some(false));

        let follow_app = LaunchArgs::parse_from_args(["--diff", "a.bin", "b.bin", "--export-html", "out.html", "--diff-theme", "follow-app"]);
        assert!(follow_app.cli_errors.is_empty());
        assert_eq!(follow_app.diff_html_overrides.theme, Some(DiffHtmlTheme::FollowApp));
    }

    #[test]
    fn test_resolve_headless_diff_export_inherits_settings_and_applies_overrides() {
        let settings = Settings {
            light_theme: "Default Light".to_string(),
            dark_theme: "Tokyo Night".to_string(),
            theme_mode: gpui_kit::component::theme::ThemeMode::Dark,
            bytes_per_row: 32,
            default_encoding: Encoding::ShiftJis,
            default_radix: DisplayRadix::Octal,
            default_group_size: ByteGroupSize::Four,
            default_endianness: ByteOrder::BigEndian,
            hex_case: HexCase::Upper,
            diff_html_export: DiffHtmlExportSettings {
                layout: DiffHtmlLayout::Unified,
                context_rows: 8,
                interactive_inspector: false,
                ..Default::default()
            },
            ..Default::default()
        };

        // Inherit settings defaults without overrides (FollowApp resolves dark_theme -> dark palette).
        let args = LaunchArgs::parse_from_args(["--diff", "a.bin", "b.bin", "--export-html", "out.html"]);
        let plan = args.resolve_headless_diff_export(&settings).unwrap().expect("headless plan");
        assert_eq!(plan.config.settings.layout, DiffHtmlLayout::Unified);
        assert_eq!(plan.config.settings.theme, DiffHtmlTheme::FollowApp);
        assert!(plan.config.palette.is_dark);
        assert_eq!(plan.config.settings.context_rows, 8);
        assert!(!plan.config.settings.interactive_inspector);
        assert!(plan.config.settings.interactive);
        assert_eq!(plan.config.display.bytes_per_row, 32);
        assert_eq!(plan.config.display.encoding, Encoding::ShiftJis);
        assert_eq!(plan.config.display.radix, DisplayRadix::Octal);
        assert_eq!(plan.config.display.group_size, ByteGroupSize::Four);
        assert!(plan.config.display.is_big_endian);
        assert_eq!(plan.config.display.hex_case, HexCase::Upper);

        // --diff-standard-hex resets to 16-byte ASCII hex while preserving explicit display/theme overrides.
        let std_hex_args = LaunchArgs::parse_from_args([
            "--diff",
            "a.bin",
            "b.bin",
            "--export-html",
            "out.html",
            "--diff-standard-hex",
            "--diff-theme",
            "Default Light",
            "--diff-encoding",
            "utf-8",
            "--diff-bytes-per-row",
            "8",
        ]);
        let std_hex_plan = std_hex_args.resolve_headless_diff_export(&settings).unwrap().expect("plan");
        assert!(!std_hex_plan.config.settings.inherit_view_display);
        assert!(!std_hex_plan.config.palette.is_dark);
        assert_eq!(std_hex_plan.config.display.radix, DisplayRadix::Hexadecimal);
        assert_eq!(std_hex_plan.config.display.group_size, ByteGroupSize::One);
        assert!(!std_hex_plan.config.display.is_big_endian);
        assert_eq!(std_hex_plan.config.display.hex_case, HexCase::Upper);
        assert_eq!(std_hex_plan.config.display.encoding, Encoding::Utf8);
        assert_eq!(std_hex_plan.config.display.bytes_per_row, 8);

        let default_std_args = LaunchArgs::parse_from_args(["--diff", "a.bin", "b.bin", "--export-html", "out.html", "--diff-standard-hex"]);
        let default_std_plan = default_std_args.resolve_headless_diff_export(&settings).unwrap().expect("plan");
        assert_eq!(default_std_plan.config.display.bytes_per_row, DEFAULT_BYTES_PER_ROW);
        assert_eq!(default_std_plan.config.display.encoding, Encoding::Ascii);
    }

    #[test]
    fn test_headless_diff_export_validation_errors() {
        let settings = Settings::default();

        // Missing --diff
        let missing_diff = LaunchArgs::parse_from_args(["--export-html", "out.html"]);
        let err = missing_diff.resolve_headless_diff_export(&settings).unwrap_err();
        assert!(err.contains("--diff"));

        // Missing output path for --export-html
        let missing_out = LaunchArgs::parse_from_args(["--diff", "a.bin", "b.bin", "--export-html"]);
        assert!(missing_out.wants_headless_diff_export());
        let err = missing_out.resolve_headless_diff_export(&settings).unwrap_err();
        assert!(err.contains("--export-html"));

        // Missing second file after --diff
        let incomplete_diff = LaunchArgs::parse_from_args(["--export-html", "out.html", "--diff", "only_one.bin"]);
        let err = incomplete_diff.resolve_headless_diff_export(&settings).unwrap_err();
        assert!(err.contains("--diff requires two file paths"));

        // Invalid enum / numeric / encoding values
        let invalid_cases = [
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-scope", "nope"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-layout", "grid"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-theme", "sepia"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-context", "999"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-max-rows", "9999999"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-encoding", "bogus-enc"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-bytes-per-row", "0"],
            vec!["--diff", "a", "b", "--export-html", "o.html", "--diff-bytes-per-row", "256"],
        ];
        for case in invalid_cases {
            let parsed = LaunchArgs::parse_from_args(case);
            assert!(parsed.resolve_headless_diff_export(&settings).is_err());
        }

        let max_bpr = LaunchArgs::parse_from_args(["--diff", "a", "b", "--export-html", "o.html", "--diff-bytes-per-row", "255"]);
        let max_plan = max_bpr.resolve_headless_diff_export(&settings).unwrap().expect("plan");
        assert_eq!(max_plan.config.display.bytes_per_row, 255);
    }
}
