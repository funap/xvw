//! Pure, headless HTML diff report generation engine.
//!
//! Generates self-contained HTML5 reports from two byte buffers and a [`DiffResult`]
//! without depending on GPUI, Tokio, or filesystem I/O.

mod html;
#[cfg(test)]
mod tests;

use std::ops::Range;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::address_map::AddressMap;
use crate::core::diff::{DiffChunk, DiffResult};
use crate::core::encoding::Encoding;
use crate::core::format::HexCase;
use crate::core::layout::{DEFAULT_BYTES_PER_ROW, MAX_BYTES_PER_ROW, MIN_BYTES_PER_ROW};
use crate::core::radix::{ByteGroupSize, DisplayRadix};

#[cfg(test)]
pub use html::render_diff_html_to_string;
pub use html::write_diff_html;

pub const DEFAULT_DIFF_HTML_CONTEXT_ROWS: usize = 4;
pub const MAX_DIFF_HTML_CONTEXT_ROWS: usize = 64;
pub const DEFAULT_DIFF_HTML_MAX_ROWS: usize = 10_000;
pub const MAX_DIFF_HTML_MAX_ROWS: usize = 1_000_000;
pub const DEFAULT_DIFF_HTML_MAX_INDEX_CHUNKS: usize = 500;

/// Controls which rows are included in the exported HTML diff report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffHtmlScope {
    /// Export only differing rows plus surrounding context lines, folding identical regions.
    #[default]
    Context,
    /// Export every row from offset 0 to max(left.len(), right.len()).
    All,
}

impl DiffHtmlScope {
    pub const ALL: [Self; 2] = [Self::Context, Self::All];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Context => "Diff with Context",
            Self::All => "All Rows",
        }
    }

    pub const fn cli_value(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::All => "all",
        }
    }

    pub fn from_cli_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "context" | "diff" | "changes" => Some(Self::Context),
            "all" | "full" => Some(Self::All),
            _ => None,
        }
    }
}

/// Initial presentation layout for the HTML diff report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffHtmlLayout {
    #[default]
    SideBySide,
    Unified,
}

impl DiffHtmlLayout {
    pub const ALL: [Self; 2] = [Self::SideBySide, Self::Unified];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SideBySide => "Side-by-Side",
            Self::Unified => "Unified",
        }
    }

    pub const fn cli_value(self) -> &'static str {
        match self {
            Self::SideBySide => "side-by-side",
            Self::Unified => "unified",
        }
    }

    pub fn from_cli_str(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "side-by-side" | "side_by_side" | "split" | "sbs" => Some(Self::SideBySide),
            "unified" | "inline" => Some(Self::Unified),
            _ => None,
        }
    }
}

/// Theme selection for the exported HTML diff report.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum DiffHtmlTheme {
    /// Follow the active (or configured) application theme at export time.
    #[default]
    FollowApp,
    /// Use a specific named `xvw` theme (for example `"Tokyo Night"` or `"Default Light"`).
    Custom(String),
}

impl DiffHtmlTheme {
    pub fn is_follow_app(&self) -> bool {
        matches!(self, Self::FollowApp)
    }

    pub fn custom_name(&self) -> Option<&str> {
        match self {
            Self::FollowApp => None,
            Self::Custom(name) => Some(name.as_str()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::FollowApp => "Follow App Theme".to_string(),
            Self::Custom(name) => name.clone(),
        }
    }

    pub fn cli_value(&self) -> &str {
        match self {
            Self::FollowApp => "follow-app",
            Self::Custom(name) => name.as_str(),
        }
    }

    /// Parses a serialized or CLI theme specification into [`DiffHtmlTheme`].
    pub fn from_setting_str(value: &str) -> Self {
        let trimmed = value.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "" | "follow-app" | "follow" | "app" | "current" | "auto" | "system" => Self::FollowApp,
            "light" => Self::Custom("Default Light".to_string()),
            "dark" => Self::Custom("Default Dark".to_string()),
            _ => Self::Custom(trimmed.to_string()),
        }
    }
}

impl Serialize for DiffHtmlTheme {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.cli_value())
    }
}

impl<'de> Deserialize<'de> for DiffHtmlTheme {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::from_setting_str(&raw))
    }
}

/// User-configurable options and persistent defaults for Diff HTML export.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiffHtmlExportSettings {
    pub scope: DiffHtmlScope,
    pub context_rows: usize,
    /// Maximum number of data rows exported (`0` disables the safety cap).
    pub max_rows: usize,
    pub layout: DiffHtmlLayout,
    pub theme: DiffHtmlTheme,
    pub inherit_view_display: bool,
    pub include_text_column: bool,
    pub include_checksums: bool,
    pub include_full_paths: bool,
    pub open_after_export: bool,
    pub interactive: bool,
    pub interactive_navigation: bool,
    pub interactive_view_toggles: bool,
    pub interactive_inspector: bool,
}

impl Default for DiffHtmlExportSettings {
    fn default() -> Self {
        Self {
            scope: DiffHtmlScope::Context,
            context_rows: DEFAULT_DIFF_HTML_CONTEXT_ROWS,
            max_rows: DEFAULT_DIFF_HTML_MAX_ROWS,
            layout: DiffHtmlLayout::SideBySide,
            theme: DiffHtmlTheme::FollowApp,
            inherit_view_display: true,
            include_text_column: true,
            include_checksums: true,
            include_full_paths: false,
            open_after_export: false,
            interactive: true,
            interactive_navigation: true,
            interactive_view_toggles: true,
            interactive_inspector: true,
        }
    }
}

impl DiffHtmlExportSettings {
    /// Clamps numeric fields to valid bounds in-place.
    pub fn sanitize(&mut self) {
        if self.context_rows > MAX_DIFF_HTML_CONTEXT_ROWS {
            self.context_rows = DEFAULT_DIFF_HTML_CONTEXT_ROWS;
        }
        if self.max_rows > MAX_DIFF_HTML_MAX_ROWS {
            self.max_rows = DEFAULT_DIFF_HTML_MAX_ROWS;
        }
    }

    /// Returns a sanitized copy of these settings.
    pub fn sanitized(mut self) -> Self {
        self.sanitize();
        self
    }

    /// Returns `true` when at least one interactive JS feature will be emitted.
    pub fn has_any_interactive_script(&self) -> bool {
        self.interactive && (self.interactive_navigation || self.interactive_view_toggles || self.interactive_inspector)
    }
}

/// Byte display formatting configuration captured from `DiffView` or global settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffHtmlDisplayConfig {
    pub bytes_per_row: usize,
    pub encoding: Encoding,
    pub radix: DisplayRadix,
    pub group_size: ByteGroupSize,
    pub is_big_endian: bool,
    pub hex_case: HexCase,
}

impl Default for DiffHtmlDisplayConfig {
    fn default() -> Self {
        Self::standard_hex(HexCase::default())
    }
}

impl DiffHtmlDisplayConfig {
    /// Standard 16 bytes/row, 1-byte lowercase/uppercase hex + ASCII representation.
    pub fn standard_hex(hex_case: HexCase) -> Self {
        Self {
            bytes_per_row: DEFAULT_BYTES_PER_ROW,
            encoding: Encoding::Ascii,
            radix: DisplayRadix::Hexadecimal,
            group_size: ByteGroupSize::One,
            is_big_endian: false,
            hex_case,
        }
    }

    /// Ensures `bytes_per_row` stays within supported display bounds.
    pub fn sanitized(mut self) -> Self {
        if !(MIN_BYTES_PER_ROW..=MAX_BYTES_PER_ROW).contains(&self.bytes_per_row) {
            self.bytes_per_row = DEFAULT_BYTES_PER_ROW;
        }
        self
    }
}

/// Resolves the effective display formatting configuration based on `settings.inherit_view_display`.
pub fn resolve_effective_display(view_display: DiffHtmlDisplayConfig, settings: &DiffHtmlExportSettings) -> DiffHtmlDisplayConfig {
    if settings.inherit_view_display {
        view_display.sanitized()
    } else {
        DiffHtmlDisplayConfig::standard_hex(view_display.hex_case)
    }
}

/// Resolved CSS color palette embedded directly into the exported HTML report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHtmlPalette {
    pub is_dark: bool,
    pub bg: String,
    pub surface: String,
    pub surface_2: String,
    pub border: String,
    pub fg: String,
    pub muted: String,
    pub accent: String,
    pub btn_bg: String,
    pub btn_fg: String,
    pub btn_hover_bg: String,
    pub btn_hover_fg: String,
    pub btn_active_bg: String,
    pub btn_active_fg: String,
    pub btn_active_hover_bg: String,
    pub btn_active_hover_fg: String,
    pub ok_bg: String,
    pub ok_fg: String,
    pub mod_bg: String,
    pub mod_fg: String,
    pub mod_bd: String,
    pub rem_bg: String,
    pub rem_fg: String,
    pub rem_bd: String,
    pub add_bg: String,
    pub add_fg: String,
    pub add_bd: String,
    pub warn_bg: String,
    pub warn_fg: String,
    pub warn_bd: String,
    pub row_diff_bg: String,
    pub hover_bg: String,
    pub active_chunk_bd: String,
}

impl Default for DiffHtmlPalette {
    fn default() -> Self {
        Self::default_light()
    }
}

impl DiffHtmlPalette {
    pub fn default_light() -> Self {
        Self {
            is_dark: false,
            bg: "#ffffff".to_string(),
            surface: "#f6f8fa".to_string(),
            surface_2: "#eef2f6".to_string(),
            border: "#d0d7de".to_string(),
            fg: "#1f2328".to_string(),
            muted: "#656d76".to_string(),
            accent: "#0969da".to_string(),
            btn_bg: "#ffffff".to_string(),
            btn_fg: "#1f2328".to_string(),
            btn_hover_bg: "#eef2f6".to_string(),
            btn_hover_fg: "#1f2328".to_string(),
            btn_active_bg: "#0969da".to_string(),
            btn_active_fg: "#ffffff".to_string(),
            btn_active_hover_bg: "#0550ae".to_string(),
            btn_active_hover_fg: "#ffffff".to_string(),
            ok_bg: "#dafbe1".to_string(),
            ok_fg: "#116329".to_string(),
            mod_bg: "#fff3cd".to_string(),
            mod_fg: "#7a4f01".to_string(),
            mod_bd: "#d4a72c".to_string(),
            rem_bg: "#ffebe9".to_string(),
            rem_fg: "#cf222e".to_string(),
            rem_bd: "#ff8182".to_string(),
            add_bg: "#dafbe1".to_string(),
            add_fg: "#116329".to_string(),
            add_bd: "#4ac26b".to_string(),
            warn_bg: "#fff8c5".to_string(),
            warn_fg: "#7a4f01".to_string(),
            warn_bd: "#d4a72c".to_string(),
            row_diff_bg: "rgba(255, 243, 205, 0.25)".to_string(),
            hover_bg: "rgba(9, 105, 218, 0.16)".to_string(),
            active_chunk_bd: "#0969da".to_string(),
        }
    }

    pub fn default_dark() -> Self {
        Self {
            is_dark: true,
            bg: "#0d1117".to_string(),
            surface: "#161b22".to_string(),
            surface_2: "#21262d".to_string(),
            border: "#30363d".to_string(),
            fg: "#e6edf3".to_string(),
            muted: "#8b949e".to_string(),
            accent: "#58a6ff".to_string(),
            btn_bg: "#0d1117".to_string(),
            btn_fg: "#e6edf3".to_string(),
            btn_hover_bg: "#21262d".to_string(),
            btn_hover_fg: "#e6edf3".to_string(),
            btn_active_bg: "#58a6ff".to_string(),
            btn_active_fg: "#0d1117".to_string(),
            btn_active_hover_bg: "#79c0ff".to_string(),
            btn_active_hover_fg: "#0d1117".to_string(),
            ok_bg: "rgba(46, 160, 67, 0.20)".to_string(),
            ok_fg: "#3fb950".to_string(),
            mod_bg: "rgba(210, 153, 34, 0.26)".to_string(),
            mod_fg: "#f0b72f".to_string(),
            mod_bd: "#d29922".to_string(),
            rem_bg: "rgba(248, 81, 73, 0.24)".to_string(),
            rem_fg: "#ff7b72".to_string(),
            rem_bd: "#f85149".to_string(),
            add_bg: "rgba(46, 160, 67, 0.24)".to_string(),
            add_fg: "#56d364".to_string(),
            add_bd: "#3fb950".to_string(),
            warn_bg: "rgba(210, 153, 34, 0.16)".to_string(),
            warn_fg: "#e3b341".to_string(),
            warn_bd: "#d29922".to_string(),
            row_diff_bg: "rgba(210, 153, 34, 0.08)".to_string(),
            hover_bg: "rgba(88, 166, 255, 0.24)".to_string(),
            active_chunk_bd: "#58a6ff".to_string(),
        }
    }
}

/// Complete configuration passed to [`write_diff_html`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHtmlExportConfig {
    pub settings: DiffHtmlExportSettings,
    pub display: DiffHtmlDisplayConfig,
    pub palette: DiffHtmlPalette,
    pub generated_at_utc: String,
}

/// One side (left or right) supplied to [`write_diff_html`].
pub struct DiffHtmlSideInput<'a> {
    pub display_name: &'a str,
    pub full_path: Option<&'a str>,
    pub data: &'a [u8],
    pub address_map: &'a AddressMap,
    pub is_dirty: bool,
    pub is_read_only: bool,
    pub sha256: Option<[u8; 32]>,
    pub crc32: Option<u32>,
}

/// Classification of an individual byte or slot in the diff view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteDiffState {
    Equal,
    Modified,
    Removed,
    Added,
}

/// Summary byte-level statistics derived from two buffers and a [`DiffResult`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiffByteStats {
    pub left_len: usize,
    pub right_len: usize,
    pub max_len: usize,
    pub equal_bytes: usize,
    pub modified_bytes: usize,
    pub removed_bytes: usize,
    pub added_bytes: usize,
    pub total_diff_bytes: usize,
    pub diff_chunk_count: usize,
    pub similarity_percent: f64,
}

/// Planned row coverage and truncation estimate prior to or during HTML generation.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffHtmlPlanEstimate {
    pub total_file_rows: usize,
    pub planned_rows: usize,
    pub exported_rows: usize,
    pub diff_chunk_count: usize,
    pub exported_diff_chunks: usize,
    pub omitted_diff_chunks: usize,
    pub total_diff_bytes: usize,
    pub truncated: bool,
    pub truncated_after_offset: Option<usize>,
    pub row_ranges: Vec<Range<usize>>,
}

/// Result metadata returned by [`write_diff_html`].
#[derive(Clone, Debug, PartialEq)]
pub struct DiffHtmlExportSummary {
    pub stats: DiffByteStats,
    pub exported_rows: usize,
    pub planned_rows: usize,
    pub truncated: bool,
    pub omitted_diff_chunks: usize,
}

/// Computes aggregate byte statistics for the compared inputs.
pub fn compute_diff_byte_stats(left_len: usize, right_len: usize, diff: &DiffResult) -> DiffByteStats {
    let max_len = left_len.max(right_len);
    let min_len = left_len.min(right_len);
    let mut modified_bytes = 0usize;
    let mut removed_bytes = 0usize;
    let mut added_bytes = 0usize;
    let mut diff_chunk_count = 0usize;

    for chunk in &diff.chunks {
        if let DiffChunk::Modified { offset, length } = *chunk {
            if length == 0 || offset >= max_len {
                continue;
            }
            diff_chunk_count += 1;
            let end = offset.saturating_add(length).min(max_len);

            if offset < min_len {
                let overlap_end = end.min(min_len);
                modified_bytes += overlap_end - offset;
            }
            if end > min_len {
                let tail_start = offset.max(min_len);
                let tail_len = end - tail_start;
                if left_len > right_len {
                    removed_bytes += tail_len;
                } else if right_len > left_len {
                    added_bytes += tail_len;
                }
            }
        }
    }

    let equal_bytes = min_len.saturating_sub(modified_bytes);
    let total_diff_bytes = modified_bytes + removed_bytes + added_bytes;
    let similarity_percent = if max_len == 0 { 100.0 } else { (equal_bytes as f64 / max_len as f64) * 100.0 };

    DiffByteStats {
        left_len,
        right_len,
        max_len,
        equal_bytes,
        modified_bytes,
        removed_bytes,
        added_bytes,
        total_diff_bytes,
        diff_chunk_count,
        similarity_percent,
    }
}

fn collect_modified_chunks(diff: &DiffResult, max_len: usize) -> Vec<(usize, usize)> {
    let mut chunks = Vec::new();
    for chunk in &diff.chunks {
        if let DiffChunk::Modified { offset, length } = *chunk
            && length > 0
            && offset < max_len
        {
            let clamped_len = length.min(max_len - offset);
            if clamped_len > 0 {
                chunks.push((offset, clamped_len));
            }
        }
    }
    chunks.sort_by_key(|&(offset, _)| offset);
    chunks
}

fn chunk_overlaps_ranges(chunk_rows: &Range<usize>, ranges: &[Range<usize>]) -> bool {
    let idx = ranges.partition_point(|r| r.end <= chunk_rows.start);
    ranges.get(idx).is_some_and(|r| r.start < chunk_rows.end)
}

/// Estimates which row ranges will be exported and whether the safety row cap triggers truncation.
pub fn estimate_diff_html_plan(
    left_len: usize,
    right_len: usize,
    diff: &DiffResult,
    settings: &DiffHtmlExportSettings,
    bytes_per_row: usize,
) -> DiffHtmlPlanEstimate {
    let bpr = bytes_per_row.max(1);
    let max_len = left_len.max(right_len);
    let total_file_rows = if max_len == 0 { 0 } else { max_len.div_ceil(bpr) };
    let stats = compute_diff_byte_stats(left_len, right_len, diff);
    let modified_chunks = collect_modified_chunks(diff, max_len);

    if total_file_rows == 0 {
        return DiffHtmlPlanEstimate {
            total_file_rows: 0,
            planned_rows: 0,
            exported_rows: 0,
            diff_chunk_count: stats.diff_chunk_count,
            exported_diff_chunks: 0,
            omitted_diff_chunks: 0,
            total_diff_bytes: stats.total_diff_bytes,
            truncated: false,
            truncated_after_offset: None,
            row_ranges: Vec::new(),
        };
    }

    let mut planned_ranges: Vec<Range<usize>> = Vec::new();
    match settings.scope {
        DiffHtmlScope::All => {
            planned_ranges.push(0..total_file_rows);
        }
        DiffHtmlScope::Context => {
            let ctx = settings.context_rows.min(MAX_DIFF_HTML_CONTEXT_ROWS);
            for &(offset, length) in &modified_chunks {
                let start_row = offset / bpr;
                let end_offset_incl = offset.saturating_add(length - 1).min(max_len - 1);
                let end_row_excl = (end_offset_incl / bpr) + 1;

                let r_start = start_row.saturating_sub(ctx);
                let r_end = end_row_excl.saturating_add(ctx).min(total_file_rows);

                if let Some(last) = planned_ranges.last_mut()
                    && r_start <= last.end
                {
                    last.end = last.end.max(r_end);
                } else {
                    planned_ranges.push(r_start..r_end);
                }
            }
        }
    }

    let planned_rows: usize = planned_ranges.iter().map(Range::len).sum();
    let max_rows_cap = if settings.max_rows == 0 {
        usize::MAX
    } else {
        settings.max_rows.min(MAX_DIFF_HTML_MAX_ROWS)
    };

    if planned_rows <= max_rows_cap {
        return DiffHtmlPlanEstimate {
            total_file_rows,
            planned_rows,
            exported_rows: planned_rows,
            diff_chunk_count: stats.diff_chunk_count,
            exported_diff_chunks: modified_chunks.len(),
            omitted_diff_chunks: 0,
            total_diff_bytes: stats.total_diff_bytes,
            truncated: false,
            truncated_after_offset: None,
            row_ranges: planned_ranges,
        };
    }

    let mut remaining = max_rows_cap;
    let mut exported_ranges = Vec::new();
    for range in planned_ranges {
        if remaining == 0 {
            break;
        }
        let take = range.len().min(remaining);
        if take > 0 {
            exported_ranges.push(range.start..(range.start + take));
            remaining -= take;
        }
    }

    let exported_rows: usize = exported_ranges.iter().map(Range::len).sum();
    let last_row_excl = exported_ranges.last().map(|r| r.end).unwrap_or(0);
    let truncated_after_offset = Some((last_row_excl.saturating_mul(bpr)).min(max_len));

    let exported_diff_chunks = modified_chunks
        .iter()
        .filter(|&&(offset, length)| {
            let start_row = offset / bpr;
            let end_offset_incl = offset.saturating_add(length - 1).min(max_len - 1);
            let end_row_excl = (end_offset_incl / bpr) + 1;
            chunk_overlaps_ranges(&(start_row..end_row_excl), &exported_ranges)
        })
        .count();
    let omitted_diff_chunks = modified_chunks.len().saturating_sub(exported_diff_chunks);

    DiffHtmlPlanEstimate {
        total_file_rows,
        planned_rows,
        exported_rows,
        diff_chunk_count: stats.diff_chunk_count,
        exported_diff_chunks,
        omitted_diff_chunks,
        total_diff_bytes: stats.total_diff_bytes,
        truncated: true,
        truncated_after_offset,
        row_ranges: exported_ranges,
    }
}

fn sanitize_stem_for_filename(path: &Path, fallback: &str) -> String {
    let raw = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "Untitled" && *s != "untitled")
        .unwrap_or(fallback);

    let mut cleaned = String::with_capacity(raw.len().min(40));
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if cleaned.chars().count() >= 40 {
            break;
        }
        let is_safe = !ch.is_control() && !matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
        let mapped = if is_safe && !ch.is_whitespace() { ch } else { '_' };
        if mapped == '_' {
            if !prev_underscore {
                cleaned.push('_');
                prev_underscore = true;
            }
        } else {
            cleaned.push(mapped);
            prev_underscore = false;
        }
    }

    let trimmed = cleaned.trim_matches(|c| c == '_' || c == '.');
    if trimmed.is_empty() { fallback.to_string() } else { trimmed.to_string() }
}

/// Builds a sanitized default `.html` report filename from the left and right file paths.
pub fn default_diff_html_filename(left_path: &Path, right_path: &Path) -> String {
    let left_stem = sanitize_stem_for_filename(left_path, "left");
    let right_stem = sanitize_stem_for_filename(right_path, "right");
    format!("diff_{left_stem}_vs_{right_stem}.html")
}

/// Formats a UNIX epoch timestamp (seconds) as `"YYYY-MM-DD HH:MM:SS UTC"`.
pub fn format_utc_timestamp(unix_secs: u64) -> String {
    let secs_of_day = unix_secs % 86_400;
    let days = (unix_secs / 86_400) as i64;

    // Howard Hinnant's civil-from-days algorithm (proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };

    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    format!("{year:04}-{m:02}-{d:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Returns the current system clock formatted as `"YYYY-MM-DD HH:MM:SS UTC"`.
pub fn current_utc_timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format_utc_timestamp(secs)
}
