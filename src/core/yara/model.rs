use super::tree::YaraRuleNode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Default timeout in seconds for a single YARA scan (`0` means unlimited).
pub const DEFAULT_YARA_SCAN_TIMEOUT_SECS: u64 = 30;
/// Maximum configurable timeout in seconds for a single YARA scan.
pub const MAX_YARA_SCAN_TIMEOUT_SECS: u64 = 600;

/// Default maximum number of match spans recorded per pattern identifier.
pub const DEFAULT_YARA_MAX_MATCHES_PER_PATTERN: usize = 1_000;
/// Minimum configurable maximum matches per pattern.
pub const MIN_YARA_MAX_MATCHES_PER_PATTERN: usize = 1;
/// Maximum configurable maximum matches per pattern.
pub const MAX_YARA_MAX_MATCHES_PER_PATTERN: usize = 100_000;

/// Default maximum disk cache size in MiB for compiled YARA bundles (`0` disables disk caching).
pub const DEFAULT_YARA_DISK_CACHE_MAX_MB: u64 = 256;
/// Maximum configurable disk cache size in MiB for compiled YARA bundles.
pub const MAX_YARA_DISK_CACHE_MAX_MB: u64 = 4_096;

/// Default maximum character count used when rendering a match preview snippet.
pub const DEFAULT_MATCH_PREVIEW_MAX_CHARS: usize = 64;

/// Persisted YARA configuration stored under `[yara]` in `settings.toml`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YaraSettings {
    pub rule_sources: Vec<PathBuf>,
    pub scan_timeout_secs: u64,
    pub max_matches_per_pattern: usize,
    pub relaxed_re_syntax: bool,
    pub inject_file_ext_vars: bool,
    pub disk_cache_max_mb: u64,
}

impl Default for YaraSettings {
    fn default() -> Self {
        Self {
            rule_sources: Vec::new(),
            scan_timeout_secs: DEFAULT_YARA_SCAN_TIMEOUT_SECS,
            max_matches_per_pattern: DEFAULT_YARA_MAX_MATCHES_PER_PATTERN,
            relaxed_re_syntax: true,
            inject_file_ext_vars: true,
            disk_cache_max_mb: DEFAULT_YARA_DISK_CACHE_MAX_MB,
        }
    }
}

impl YaraSettings {
    /// Clamps numeric parameters and deduplicates non-empty rule source paths preserving order.
    pub fn sanitized(mut self) -> Self {
        self.scan_timeout_secs = self.scan_timeout_secs.min(MAX_YARA_SCAN_TIMEOUT_SECS);
        self.max_matches_per_pattern = self
            .max_matches_per_pattern
            .clamp(MIN_YARA_MAX_MATCHES_PER_PATTERN, MAX_YARA_MAX_MATCHES_PER_PATTERN);
        self.disk_cache_max_mb = self.disk_cache_max_mb.min(MAX_YARA_DISK_CACHE_MAX_MB);

        let mut seen = HashSet::new();
        let mut deduped = Vec::with_capacity(self.rule_sources.len());
        for path in self.rule_sources {
            if path.as_os_str().is_empty() {
                continue;
            }
            if seen.insert(path.clone()) {
                deduped.push(path);
            }
        }
        self.rule_sources = deduped;
        self
    }

    /// Adds a rule source path if it is non-empty and not already present. Returns `true` if inserted.
    pub fn add_rule_source(&mut self, path: PathBuf) -> bool {
        if path.as_os_str().is_empty() || self.rule_sources.contains(&path) {
            return false;
        }
        self.rule_sources.push(path);
        true
    }

    /// Removes a rule source path. Returns `true` if removed.
    pub fn remove_rule_source(&mut self, path: &Path) -> bool {
        let before = self.rule_sources.len();
        self.rule_sources.retain(|p| p.as_path() != path);
        self.rule_sources.len() != before
    }
}

/// Persisted enable/disable overrides for YARA rule folders and individual rule files.
///
/// Stored separately from `settings.toml` (`yara_state.toml`) so large rule trees stay
/// decoupled from core application preferences. Unlisted paths inherit their nearest
/// ancestor folder override, defaulting to `true` when no ancestor override exists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YaraRuleSelectionState {
    pub folder_states: BTreeMap<PathBuf, bool>,
    pub file_states: BTreeMap<PathBuf, bool>,
}

impl YaraRuleSelectionState {
    /// Deserializes selection state from a TOML string.
    pub fn from_toml_str(input: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(input)
    }

    /// Serializes selection state to a pretty TOML string.
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Returns the inherited enable state from the nearest ancestor folder override, defaulting to `true`.
    pub fn inherited_for(&self, path: &Path) -> bool {
        for ancestor in path.ancestors().skip(1) {
            if let Some(&enabled) = self.folder_states.get(ancestor) {
                return enabled;
            }
        }
        true
    }

    /// Returns whether `file_path` is effectively enabled for scanning.
    pub fn is_file_enabled(&self, file_path: &Path) -> bool {
        if let Some(&enabled) = self.file_states.get(file_path) {
            return enabled;
        }
        self.inherited_for(file_path)
    }

    /// Sets the explicit enable state for a single rule file, pruning redundant overrides.
    pub fn set_file_enabled(&mut self, file_path: &Path, enabled: bool) {
        self.file_states.remove(file_path);
        if enabled != self.inherited_for(file_path) {
            self.file_states.insert(file_path.to_path_buf(), enabled);
        }
    }

    /// Sets the enable state for a folder and clears explicit overrides on its descendants.
    pub fn set_folder_enabled(&mut self, folder_path: &Path, enabled: bool, descendant_files: &[PathBuf], descendant_folders: &[PathBuf]) {
        for file in descendant_files {
            self.file_states.remove(file);
        }
        for folder in descendant_folders {
            self.folder_states.remove(folder);
        }
        if enabled != self.inherited_for(folder_path) {
            self.folder_states.insert(folder_path.to_path_buf(), enabled);
        } else {
            self.folder_states.remove(folder_path);
        }
    }

    /// Enables or disables all discovered root rule sources cleanly.
    pub fn set_all_enabled(&mut self, enabled: bool, roots: &[YaraRuleNode]) {
        self.folder_states.clear();
        self.file_states.clear();
        if !enabled {
            for root in roots {
                match root {
                    YaraRuleNode::Folder { path, .. } => {
                        self.folder_states.insert(path.clone(), false);
                    }
                    YaraRuleNode::File { path, .. } => {
                        self.file_states.insert(path.clone(), false);
                    }
                }
            }
        }
    }

    /// Disables all rules and enables only `target_file`.
    pub fn enable_only_file(&mut self, target_file: &Path, roots: &[YaraRuleNode]) {
        self.set_all_enabled(false, roots);
        self.set_file_enabled(target_file, true);
    }
}

/// Target byte range within the active document for a YARA scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum YaraScanScope {
    FullDocument,
    Selection(Range<usize>),
}

/// Standard YARA external variables derived from the active document path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YaraExternalVars {
    pub filename: String,
    pub filepath: String,
    pub extension: String,
}

impl YaraExternalVars {
    /// Builds external variables from a document path.
    pub fn from_document_path(path: &Path) -> Self {
        let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let filepath = path.to_string_lossy().into_owned();
        let extension = path.extension().map(|ext| format!(".{}", ext.to_string_lossy())).unwrap_or_default();
        Self { filename, filepath, extension }
    }
}

/// Severity of a rule compilation or loading diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum YaraDiagnosticSeverity {
    Error,
    Warning,
}

/// Diagnostic produced while reading or compiling a YARA rule source file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YaraCompileDiagnostic {
    pub path: PathBuf,
    pub severity: YaraDiagnosticSeverity,
    pub message: String,
}

/// Rule metadata value converted from `yara_x::MetaValue`.
#[derive(Clone, Debug, PartialEq)]
pub enum YaraMetaValue {
    Integer(i64),
    Float(f64),
    Bool(bool),
    String(String),
    Bytes(Vec<u8>),
}

impl YaraMetaValue {
    /// Formats this metadata value for human-readable UI display.
    pub fn format_display(&self) -> String {
        match self {
            Self::Integer(v) => v.to_string(),
            Self::Float(v) => v.to_string(),
            Self::Bool(v) => v.to_string(),
            Self::String(s) => s.clone(),
            Self::Bytes(bytes) => format_match_preview(bytes, DEFAULT_MATCH_PREVIEW_MAX_CHARS),
        }
    }
}

/// Single byte-range match recorded for a YARA pattern.
///
/// `offset` is always a document `BufferOffset` (never a sparse `PhysicalAddress`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YaraMatchSpan {
    pub offset: usize,
    pub len: usize,
    pub preview: String,
}

/// Matches collected for one pattern identifier inside a matching rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YaraPatternMatch {
    pub identifier: String,
    pub matches: Vec<YaraMatchSpan>,
    pub truncated: bool,
}

/// Complete match entry for a single matching YARA rule.
#[derive(Clone, Debug, PartialEq)]
pub struct YaraRuleMatch {
    pub identifier: String,
    pub namespace: String,
    pub source_path: Option<PathBuf>,
    pub tags: Vec<String>,
    pub metadata: Vec<(String, YaraMetaValue)>,
    pub patterns: Vec<YaraPatternMatch>,
}

impl YaraRuleMatch {
    /// Returns the total number of recorded pattern matches across all patterns in this rule.
    pub fn total_matches(&self) -> usize {
        self.patterns.iter().map(|p| p.matches.len()).sum()
    }

    /// Returns the earliest `BufferOffset` among all recorded pattern matches, if any.
    pub fn first_offset(&self) -> Option<usize> {
        self.patterns.iter().flat_map(|p| p.matches.iter().map(|m| m.offset)).min()
    }
}

/// Outcome of compiling and executing a YARA scan against a document slice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YaraScanResult {
    pub rules: Vec<YaraRuleMatch>,
    pub diagnostics: Vec<YaraCompileDiagnostic>,
    pub compiled_file_count: usize,
    pub skipped_file_count: usize,
    pub elapsed_ms: u64,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl YaraScanResult {
    /// Returns the total number of pattern match spans across all matching rules.
    pub fn total_matches(&self) -> usize {
        self.rules.iter().map(YaraRuleMatch::total_matches).sum()
    }

    /// Returns the number of error-severity diagnostics recorded during compilation/loading.
    pub fn error_count(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == YaraDiagnosticSeverity::Error).count()
    }

    /// Returns whether any pattern match list hit the configured per-pattern cap.
    pub fn has_truncated_patterns(&self) -> bool {
        self.rules.iter().any(|r| r.patterns.iter().any(|p| p.truncated))
    }
}

/// Ordering modes for the YARA scan results list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum YaraResultSort {
    #[default]
    RuleName,
    MatchCount,
    FirstOffset,
}

impl YaraResultSort {
    /// Cycles to the next sort order.
    pub fn next(self) -> Self {
        match self {
            Self::RuleName => Self::MatchCount,
            Self::MatchCount => Self::FirstOffset,
            Self::FirstOffset => Self::RuleName,
        }
    }
}

/// Filters and sorts matching rule indices without mutating the underlying result slice.
///
/// The case-insensitive query matches against rule identifier, namespace, tags, metadata keys/values,
/// and pattern identifiers.
pub fn filter_and_sort_rules(rules: &[YaraRuleMatch], query: &str, sort: YaraResultSort) -> Vec<usize> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();

    let mut indices: Vec<usize> = rules
        .iter()
        .enumerate()
        .filter(|(_, rule)| {
            if terms.is_empty() {
                return true;
            }
            terms.iter().all(|term| rule_matches_term(rule, term))
        })
        .map(|(idx, _)| idx)
        .collect();

    indices.sort_by(|&a, &b| {
        let ra = &rules[a];
        let rb = &rules[b];
        match sort {
            YaraResultSort::RuleName => ra
                .identifier
                .to_lowercase()
                .cmp(&rb.identifier.to_lowercase())
                .then_with(|| ra.identifier.cmp(&rb.identifier))
                .then_with(|| ra.namespace.cmp(&rb.namespace)),
            YaraResultSort::MatchCount => rb
                .total_matches()
                .cmp(&ra.total_matches())
                .then_with(|| ra.identifier.to_lowercase().cmp(&rb.identifier.to_lowercase()))
                .then_with(|| ra.identifier.cmp(&rb.identifier)),
            YaraResultSort::FirstOffset => match (ra.first_offset(), rb.first_offset()) {
                (Some(oa), Some(ob)) => oa.cmp(&ob),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| ra.identifier.to_lowercase().cmp(&rb.identifier.to_lowercase()))
            .then_with(|| ra.identifier.cmp(&rb.identifier)),
        }
    });

    indices
}

fn rule_matches_term(rule: &YaraRuleMatch, term_lower: &str) -> bool {
    if rule.identifier.to_lowercase().contains(term_lower) || rule.namespace.to_lowercase().contains(term_lower) {
        return true;
    }
    if rule.tags.iter().any(|t| t.to_lowercase().contains(term_lower)) {
        return true;
    }
    if rule
        .metadata
        .iter()
        .any(|(k, v)| k.to_lowercase().contains(term_lower) || v.format_display().to_lowercase().contains(term_lower))
    {
        return true;
    }
    rule.patterns.iter().any(|p| p.identifier.to_lowercase().contains(term_lower))
}

/// Formats a byte count using human-readable binary units for cache usage display.
pub fn format_yara_cache_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// Formats matched bytes into a safe, bounded single-line preview string.
///
/// Valid UTF-8 data that is mostly printable is displayed as escaped text (truncated on Unicode
/// scalar boundaries). Binary or invalid UTF-8 data is rendered as space-separated hex bytes.
pub fn format_match_preview(bytes: &[u8], max_chars: usize) -> String {
    if bytes.is_empty() || max_chars == 0 {
        return String::new();
    }

    if let Ok(text) = std::str::from_utf8(bytes)
        && is_mostly_printable(text)
    {
        let mut out = String::new();
        let mut char_count = 0usize;
        let mut truncated = false;
        for ch in text.chars() {
            let escaped = match ch {
                '\n' => "\\n",
                '\r' => "\\r",
                '\t' => "\\t",
                '\0' => "\\0",
                c if c.is_control() => {
                    let fallback = format!("\\x{:02x}", c as u32);
                    let needed = fallback.chars().count();
                    if char_count + needed > max_chars {
                        truncated = true;
                        break;
                    }
                    out.push_str(&fallback);
                    char_count += needed;
                    continue;
                }
                _ => {
                    if char_count + 1 > max_chars {
                        truncated = true;
                        break;
                    }
                    out.push(ch);
                    char_count += 1;
                    continue;
                }
            };
            let needed = escaped.chars().count();
            if char_count + needed > max_chars {
                truncated = true;
                break;
            }
            out.push_str(escaped);
            char_count += needed;
        }
        if truncated {
            out.push('…');
        }
        return out;
    }

    // Binary fallback: hex bytes up to budget.
    let max_bytes = ((max_chars + 1) / 3).max(1);
    let show_len = bytes.len().min(max_bytes);
    let mut out = String::with_capacity(show_len * 3 + 1);
    for (i, byte) in bytes[..show_len].iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02X}");
    }
    if bytes.len() > show_len {
        out.push('…');
    }
    out
}

fn is_mostly_printable(text: &str) -> bool {
    let mut total = 0usize;
    let mut printable = 0usize;
    for ch in text.chars().take(128) {
        total += 1;
        if !ch.is_control() || matches!(ch, '\n' | '\r' | '\t') {
            printable += 1;
        }
    }
    total > 0 && printable * 4 >= total * 3
}
