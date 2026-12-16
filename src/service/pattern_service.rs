//! Persistence and conditional asynchronous scanning service for pattern matching.
//!
//! Patterns are persisted independently of `settings.toml` in `<config_dir>/xvw/patterns.toml`
//! so arbitrary numbers of groups and rules can be stored without bloating app preferences.
//! Full-file background scans are ONLY spawned when at least one active rule enables logical
//! line breaks; color-only rules scan only the visible viewport on demand.

use crate::core::buffer::Buffer;
use crate::core::encoding::Encoding;
use crate::core::pattern::{
    MAX_PATTERN_LINE_BREAKS, PatternBreakScanResult, PatternCodecError, PatternCollection, PatternRule, compile_active_line_break_rules, find_next_rule_match,
    find_prev_rule_match, from_toml_str, scan_pattern_line_breaks, to_toml_string,
};
use crate::core::search::SearchParseError;
use gpui_kit::{App, BorrowAppContext, Global, Task};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const APPLICATION_CONFIG_DIRECTORY: &str = "xvw";
const PATTERNS_FILE_NAME: &str = "patterns.toml";

static SAVE_GENERATION: AtomicU64 = AtomicU64::new(0);
static TEMP_FILE_NONCE: AtomicU64 = AtomicU64::new(0);
static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static PATTERNS_LOAD_FAILED: AtomicBool = AtomicBool::new(false);

/// Typed errors returned while reading, writing, importing, or exporting pattern collections.
#[derive(Debug)]
pub enum PatternServiceError {
    Io(std::io::Error),
    Codec(PatternCodecError),
}

impl Display for PatternServiceError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Codec(err) => write!(f, "{err}"),
        }
    }
}

impl Error for PatternServiceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Codec(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for PatternServiceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<PatternCodecError> for PatternServiceError {
    fn from(value: PatternCodecError) -> Self {
        Self::Codec(value)
    }
}

/// Application-wide reactive registry holding the persisted `PatternCollection` and its revision.
#[derive(Clone, Debug, Default)]
pub struct PatternRegistry {
    pub collection: PatternCollection,
    pub revision: u64,
}

impl Global for PatternRegistry {}

impl PatternRegistry {
    pub fn from_collection(collection: PatternCollection) -> Self {
        Self { collection, revision: 1 }
    }

    /// Mutates the global pattern collection, bumps its revision (notifying all observers),
    /// and schedules an asynchronous background save to `patterns.toml`.
    pub fn mutate<R>(cx: &mut App, f: impl FnOnce(&mut PatternCollection) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let mut snapshot = None;
        let result = cx.update_global::<Self, _>(|reg, _| {
            let out = f(&mut reg.collection);
            reg.revision = reg.revision.wrapping_add(1);
            snapshot = Some(reg.collection.clone());
            out
        });
        if let Some(collection) = snapshot {
            PatternService::save_async(collection, cx);
        }
        result
    }
}

/// Returns the platform-specific config path for persisted patterns (`<config_dir>/xvw/patterns.toml`).
pub fn patterns_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(APPLICATION_CONFIG_DIRECTORY).join(PATTERNS_FILE_NAME))
}

fn backup_corrupted_patterns(path: &Path) {
    let backup = path.with_extension("toml.bak");
    if let Err(err) = fs::copy(path, &backup) {
        eprintln!("Failed to back up corrupted patterns file {}: {err}", path.display());
    }
}

/// Registers a synchronous quit flush so the latest pattern edits are never lost on rapid exit.
pub fn register_quit_handler(cx: &App) {
    cx.on_app_quit(|cx| {
        let collection = cx.try_global::<PatternRegistry>().map(|reg| reg.collection.clone());
        async move {
            let Some(collection) = collection else {
                return;
            };
            let Some(path) = patterns_path() else {
                return;
            };
            if PATTERNS_LOAD_FAILED.load(Ordering::Acquire) && SAVE_GENERATION.load(Ordering::Acquire) == 0 {
                eprintln!(
                    "Skipping overwrite of patterns at {} because startup load failed and patterns were not modified",
                    path.display()
                );
                return;
            }
            let lock = SAVE_LOCK.get_or_init(|| Mutex::new(()));
            let _guard = lock.lock().expect("patterns save lock");
            if let Err(err) = PatternService::save_to(&path, &collection) {
                eprintln!("Failed to save patterns to {}: {err}", path.display());
            }
        }
    })
    .detach();
}

/// Service orchestrating pattern file persistence, conditional line-break scanning, and single-shot jump search.
#[derive(Debug, Clone, Default)]
pub struct PatternService;

impl PatternService {
    pub fn new() -> Self {
        Self
    }

    /// Loads persisted patterns from the default platform path, falling back cleanly on missing or damaged files.
    pub fn load_or_default() -> PatternCollection {
        let Some(path) = patterns_path() else {
            return PatternCollection::default();
        };
        match Self::load_from(&path) {
            Ok(collection) => collection,
            Err(PatternServiceError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => PatternCollection::default(),
            Err(err) => {
                eprintln!("Failed to load patterns from {}: {err}", path.display());
                PATTERNS_LOAD_FAILED.store(true, Ordering::Release);
                backup_corrupted_patterns(&path);
                PatternCollection::default()
            }
        }
    }

    /// Loads a `PatternCollection` from an explicit TOML file path.
    pub fn load_from(path: &Path) -> Result<PatternCollection, PatternServiceError> {
        let content = fs::read_to_string(path)?;
        Ok(from_toml_str(&content)?)
    }

    /// Saves a `PatternCollection` atomically to an explicit TOML file path.
    pub fn save_to(path: &Path, collection: &PatternCollection) -> Result<(), PatternServiceError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let serialized = to_toml_string(collection)?;
        let temp_path = next_temp_path(path);
        let write_result = (|| -> std::io::Result<()> {
            use std::io::Write as _;
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&temp_path);
            return Err(PatternServiceError::Io(err));
        }
        if let Err(rename_err) = fs::rename(&temp_path, path) {
            // Windows does not always allow renaming over an existing file; fall back to direct write.
            if let Err(write_err) = fs::copy(&temp_path, path) {
                let _ = fs::remove_file(&temp_path);
                return Err(PatternServiceError::Io(if write_err.kind() == std::io::ErrorKind::Other {
                    rename_err
                } else {
                    write_err
                }));
            }
            let _ = fs::remove_file(&temp_path);
        }
        Ok(())
    }

    /// Persists `collection` to the default patterns file on a background executor thread.
    pub fn save_async(collection: PatternCollection, cx: &App) {
        let Some(path) = patterns_path() else {
            return;
        };
        let generation = SAVE_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
        cx.background_executor()
            .spawn(async move {
                let lock = SAVE_LOCK.get_or_init(|| Mutex::new(()));
                let _guard = lock.lock().expect("patterns save lock");
                if SAVE_GENERATION.load(Ordering::Acquire) != generation {
                    return;
                }
                if let Err(err) = Self::save_to(&path, &collection) {
                    eprintln!("Failed to save patterns to {}: {err}", path.display());
                }
            })
            .detach();
    }

    /// Exports `collection` to a user-selected TOML file.
    pub fn export_to_file(path: &Path, collection: &PatternCollection) -> Result<(), PatternServiceError> {
        Self::save_to(path, collection)
    }

    /// Imports a `PatternCollection` from a user-selected TOML file.
    pub fn import_from_file(path: &Path) -> Result<PatternCollection, PatternServiceError> {
        Self::load_from(path)
    }

    /// Conditionally runs an asynchronous background scan for logical line breaks.
    ///
    /// If no active rule enables logical line breaks, returns immediately without spawning
    /// any full-file work (zero overhead on large files for color-only patterns).
    pub fn scan_line_breaks(
        &self,
        buffer: Buffer,
        segments: Vec<Range<usize>>,
        collection: PatternCollection,
        default_encoding: Encoding,
        cancel: Arc<AtomicBool>,
        cx: &App,
    ) -> Task<PatternBreakScanResult> {
        if !collection.has_active_line_break_rules() || buffer.is_empty() {
            return Task::ready(PatternBreakScanResult::default());
        }
        let compiled = compile_active_line_break_rules(&collection, default_encoding);
        if compiled.is_empty() {
            return Task::ready(PatternBreakScanResult::default());
        }
        cx.background_executor()
            .spawn(async move { scan_pattern_line_breaks(buffer.data(), &compiled, &segments, MAX_PATTERN_LINE_BREAKS, Some(&cancel)) })
    }

    /// Single-shot background search for the next occurrence of `rule` from `from_offset`.
    pub fn find_next_match(
        &self,
        buffer: Buffer,
        segments: Vec<Range<usize>>,
        rule: PatternRule,
        default_encoding: Encoding,
        from_offset: usize,
        cx: &App,
    ) -> Task<PatternJumpResult> {
        cx.background_executor()
            .spawn(async move { find_next_rule_match(buffer.data(), &rule, default_encoding, from_offset, &segments) })
    }

    /// Single-shot background search for the previous occurrence of `rule` strictly before `before_offset`.
    pub fn find_prev_match(
        &self,
        buffer: Buffer,
        segments: Vec<Range<usize>>,
        rule: PatternRule,
        default_encoding: Encoding,
        before_offset: usize,
        cx: &App,
    ) -> Task<PatternJumpResult> {
        cx.background_executor()
            .spawn(async move { find_prev_rule_match(buffer.data(), &rule, default_encoding, before_offset, &segments) })
    }
}

/// Result of a single-shot next/previous pattern jump search (`Some((range, wrapped))`).
pub type PatternJumpResult = Result<Option<(Range<usize>, bool)>, SearchParseError>;

fn next_temp_path(path: &Path) -> PathBuf {
    let nonce = TEMP_FILE_NONCE.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(
        ".{}.tmp.{}.{nonce}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or(PATTERNS_FILE_NAME),
        std::process::id(),
    );
    path.with_file_name(temp_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pattern::{PatternColor, PatternLineBreak, PatternMode, PatternPaletteColor};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_next_temp_path_is_unique_across_consecutive_saves() {
        let target = Path::new("/tmp/xvw_patterns_unique_test.toml");
        let first = next_temp_path(target);
        let second = next_temp_path(target);
        assert_ne!(first, second, "consecutive save_to/export_to_file calls must not collide on temp path");
    }

    #[test]
    fn test_save_to_failure_cleans_up_temp_file() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        let dir = std::env::temp_dir().join(format!("xvw-pattern-service-dir-{}-{nonce}", std::process::id()));
        let target_dir = dir.join("dir_target");
        fs::create_dir_all(&target_dir).expect("create target dir");

        let col = PatternCollection::default();
        let err = PatternService::save_to(&target_dir, &col).expect_err("saving onto a directory must fail");
        assert!(matches!(err, PatternServiceError::Io(_)));

        let entries: Vec<_> = fs::read_dir(&dir).expect("read dir").map(|e| e.expect("entry").file_name()).collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("dir_target")]);

        let _ = fs::remove_dir_all(&dir);
    }

    struct TempFileGuard(PathBuf);

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn temp_path(label: &str) -> TempFileGuard {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        TempFileGuard(std::env::temp_dir().join(format!("xvw-pattern-service-{label}-{}-{nonce}.toml", std::process::id())))
    }

    #[test]
    fn test_pattern_service_save_load_and_export_import() {
        let guard = temp_path("roundtrip");
        let mut col = PatternCollection::default();
        let gid = col.add_group("Serial");
        let mut rule = PatternRule::new("Frame Sync", PatternMode::Hex, "AA 55 ??");
        rule.bg_color = PatternColor::Preset(PatternPaletteColor::Teal);
        rule.fg_color = PatternColor::Preset(PatternPaletteColor::White);
        rule.line_break = PatternLineBreak::Before;
        col.add_rule(Some(&gid), rule);

        PatternService::save_to(&guard.0, &col).expect("save_to");
        let loaded = PatternService::load_from(&guard.0).expect("load_from");
        assert_eq!(loaded, col);

        let imported = PatternService::import_from_file(&guard.0).expect("import");
        assert_eq!(imported.total_rules(), 1);
    }

    #[test]
    fn test_pattern_service_invalid_toml_returns_error() {
        let guard = temp_path("invalid");
        fs::write(&guard.0, "[[groups]\nbroken = [").expect("write");
        let err = PatternService::load_from(&guard.0).expect_err("must fail");
        assert!(matches!(err, PatternServiceError::Codec(_)));
    }
}
