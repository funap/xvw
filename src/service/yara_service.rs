//! Orchestration, rule discovery, state persistence, compilation caching, and async scanning for YARA.

use crate::core::buffer::Buffer;
use crate::core::dealloc::discard_in_background;
use crate::core::yara::{
    CompiledYaraBundle, YaraCompileDiagnostic, YaraCompileOptions, YaraDiagnosticSeverity, YaraExternalVars, YaraRuleNode, YaraRuleSelectionState,
    YaraScanResult, YaraScanScope, YaraSettings, YaraSourceInput, compile_sources, is_yara_rule_extension, scan_compiled, sort_rule_nodes,
};
use gpui_kit::{App, BorrowAppContext, Global, Task};
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const APPLICATION_CONFIG_DIRECTORY: &str = "xvw";
const YARA_STATE_FILE_NAME: &str = "yara_state.toml";
const YARA_CACHE_DIRECTORY: &str = "yara_cache";
const YARA_CACHE_FILE_EXTENSION: &str = "yrxcache";
const MAX_DISK_CACHE_ENTRIES: usize = 64;
#[cfg(test)]
const MAX_DISK_CACHE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum recursion depth while discovering `.yar`/`.yara` rule files inside a configured folder.
pub const MAX_DISCOVERY_DEPTH: usize = 16;
/// Maximum total number of discovered rule files across all configured sources.
pub const MAX_DISCOVERED_FILES: usize = 5_000;

static TEMP_FILE_NONCE: AtomicU64 = AtomicU64::new(0);
static SAVE_COORDINATOR: OnceLock<YaraStateSaveCoordinator> = OnceLock::new();

struct YaraStateSaveCoordinator {
    pending_generation: AtomicU64,
    flushed_generation: AtomicU64,
    save_lock: Mutex<()>,
}

impl YaraStateSaveCoordinator {
    fn new() -> Self {
        Self {
            pending_generation: AtomicU64::new(0),
            flushed_generation: AtomicU64::new(0),
            save_lock: Mutex::new(()),
        }
    }

    fn global() -> &'static Self {
        SAVE_COORDINATOR.get_or_init(Self::new)
    }

    fn begin_save(&self) -> u64 {
        self.pending_generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    fn save_generation(&self, generation: u64, path: &Path, state: &YaraRuleSelectionState) -> Result<bool, YaraServiceError> {
        let _guard = self.save_lock.lock().expect("yara state save lock");
        if self.pending_generation.load(Ordering::Acquire) != generation || self.flushed_generation.load(Ordering::Acquire) >= generation {
            return Ok(false);
        }
        YaraService::save_selection_to(path, state)?;
        self.flushed_generation.store(generation, Ordering::Release);
        Ok(true)
    }

    fn flush_on_quit(&self, path: &Path, state: &YaraRuleSelectionState) -> Result<bool, YaraServiceError> {
        let pending = self.pending_generation.load(Ordering::Acquire);
        if pending == 0 || pending <= self.flushed_generation.load(Ordering::Acquire) {
            return Ok(false);
        }
        let _guard = self.save_lock.lock().expect("yara state save lock");
        let pending = self.pending_generation.load(Ordering::Acquire);
        if pending <= self.flushed_generation.load(Ordering::Acquire) {
            return Ok(false);
        }
        YaraService::save_selection_to(path, state)?;
        self.flushed_generation.store(pending, Ordering::Release);
        Ok(true)
    }
}

/// Errors produced while reading or saving `yara_state.toml`.
#[derive(Debug)]
pub enum YaraServiceError {
    Io(std::io::Error),
    Serialize(toml::ser::Error),
    Deserialize(toml::de::Error),
}

impl Display for YaraServiceError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Serialize(err) => write!(f, "serialization error: {err}"),
            Self::Deserialize(err) => write!(f, "invalid TOML: {err}"),
        }
    }
}

impl Error for YaraServiceError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Serialize(err) => Some(err),
            Self::Deserialize(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for YaraServiceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<toml::ser::Error> for YaraServiceError {
    fn from(value: toml::ser::Error) -> Self {
        Self::Serialize(value)
    }
}

impl From<toml::de::Error> for YaraServiceError {
    fn from(value: toml::de::Error) -> Self {
        Self::Deserialize(value)
    }
}

/// Snapshot of compiled YARA cache usage across disk and memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct YaraCacheStats {
    pub disk_bytes: u64,
    pub disk_files: usize,
    pub has_memory_cache: bool,
}

/// Application-wide reactive registry holding YARA rule selection overrides and the discovered tree.
#[derive(Clone, Debug, Default)]
pub struct YaraRegistry {
    pub selection: YaraRuleSelectionState,
    pub rule_tree: Arc<Vec<YaraRuleNode>>,
    pub is_loading_rules: bool,
    pub cache_stats: Option<YaraCacheStats>,
    pub revision: u64,
}

impl Global for YaraRegistry {}

impl YaraRegistry {
    pub fn from_selection(selection: YaraRuleSelectionState) -> Self {
        Self {
            selection,
            rule_tree: Arc::new(Vec::new()),
            is_loading_rules: false,
            cache_stats: None,
            revision: 1,
        }
    }

    /// Mutates the persisted rule selection state, bumps `revision`, and schedules an async save.
    pub fn mutate_selection<R>(cx: &mut App, f: impl FnOnce(&mut YaraRuleSelectionState) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let mut snapshot = None;
        let result = cx.update_global::<Self, _>(|reg, _| {
            let out = f(&mut reg.selection);
            reg.revision = reg.revision.wrapping_add(1);
            snapshot = Some(reg.selection.clone());
            out
        });
        if let Some(selection) = snapshot {
            YaraService::save_selection_async(selection, cx);
        }
        result
    }

    /// Replaces the discovered rule tree and clears the loading flag.
    pub fn set_rule_tree(cx: &mut App, tree: Vec<YaraRuleNode>) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        cx.update_global::<Self, _>(|reg, _| {
            reg.rule_tree = Arc::new(tree);
            reg.is_loading_rules = false;
            reg.revision = reg.revision.wrapping_add(1);
        });
    }

    /// Updates the loading indicator state for rule discovery.
    pub fn set_loading(cx: &mut App, loading: bool) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        cx.update_global::<Self, _>(|reg, _| {
            if reg.is_loading_rules != loading {
                reg.is_loading_rules = loading;
                reg.revision = reg.revision.wrapping_add(1);
            }
        });
    }

    /// Updates the cached disk/memory usage snapshot and notifies observers.
    pub fn set_cache_stats(cx: &mut App, stats: YaraCacheStats) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        cx.update_global::<Self, _>(|reg, _| {
            reg.cache_stats = Some(stats);
            reg.revision = reg.revision.wrapping_add(1);
        });
    }
}

/// Returns the platform-specific config path for persisted YARA rule toggles (`<config_dir>/xvw/yara_state.toml`).
pub fn yara_state_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(APPLICATION_CONFIG_DIRECTORY).join(YARA_STATE_FILE_NAME))
}

/// Returns the platform-specific cache directory for compiled YARA bundles (`<config_dir>/xvw/yara_cache`).
pub fn yara_cache_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(APPLICATION_CONFIG_DIRECTORY).join(YARA_CACHE_DIRECTORY))
}

fn backup_corrupted_state(path: &Path) {
    let backup = path.with_extension("toml.bak");
    if let Err(err) = fs::copy(path, &backup) {
        eprintln!("Failed to back up corrupted yara state file {}: {err}", path.display());
    }
}

/// Registers a synchronous quit flush so pending YARA rule toggle changes are retained on rapid exit.
pub fn register_quit_handler(cx: &App) {
    cx.on_app_quit(|cx| {
        let selection = cx.try_global::<YaraRegistry>().map(|reg| reg.selection.clone());
        async move {
            let Some(selection) = selection else {
                return;
            };
            let Some(path) = yara_state_path() else {
                return;
            };
            if let Err(err) = YaraStateSaveCoordinator::global().flush_on_quit(&path, &selection) {
                eprintln!("Failed to save YARA state to {}: {err}", path.display());
            }
        }
    })
    .detach();
}

/// High-level phase reported by [`YaraScanProgress`] during a background scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum YaraScanPhase {
    Idle = 0,
    Reading = 1,
    Compiling = 2,
    Scanning = 3,
    LoadingCache = 4,
}

impl YaraScanPhase {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Reading,
            2 => Self::Compiling,
            3 => Self::Scanning,
            4 => Self::LoadingCache,
            _ => Self::Idle,
        }
    }
}

/// Lock-free progress tracker shared between a background YARA scan and the UI panel.
#[derive(Debug, Default)]
pub struct YaraScanProgress {
    phase: AtomicU8,
    done: AtomicUsize,
    total: AtomicUsize,
}

impl YaraScanProgress {
    pub fn set_phase(&self, phase: YaraScanPhase, done: usize, total: usize) {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.phase.store(phase as u8, Ordering::Release);
    }

    pub fn snapshot(&self) -> (YaraScanPhase, usize, usize) {
        let phase = YaraScanPhase::from_u8(self.phase.load(Ordering::Acquire));
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed);
        (phase, done, total)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileFingerprint {
    path: PathBuf,
    len: u64,
    mtime_nanos: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CompileCacheKey {
    files: Vec<FileFingerprint>,
    relaxed_re_syntax: bool,
    inject_file_ext_vars: bool,
}

impl CompileCacheKey {
    fn cache_hash_hex(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"xvw-yara-cache-key-v1\0");
        hasher.update([u8::from(self.relaxed_re_syntax), u8::from(self.inject_file_ext_vars)]);
        hasher.update((self.files.len() as u64).to_le_bytes());
        for fp in &self.files {
            let path_bytes = fp.path.as_os_str().as_encoded_bytes();
            hasher.update((path_bytes.len() as u64).to_le_bytes());
            hasher.update(path_bytes);
            hasher.update(fp.len.to_le_bytes());
            hasher.update(fp.mtime_nanos.to_le_bytes());
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        hex
    }
}

struct CachedCompiledRules {
    key: CompileCacheKey,
    bundle: Arc<CompiledYaraBundle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CacheLookupOutcome {
    MemoryHit,
    DiskHit,
    Compiled,
}

/// Service handling rule discovery, `yara_state.toml` persistence, compilation caching, and async scanning.
#[derive(Clone)]
pub struct YaraService {
    cache: Arc<Mutex<Option<CachedCompiledRules>>>,
    disk_cache_dir: Option<PathBuf>,
    disk_cache_lock: Arc<Mutex<()>>,
    pending_disk_clear: Arc<AtomicBool>,
}

impl Default for YaraService {
    fn default() -> Self {
        Self::new()
    }
}

impl YaraService {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(None)),
            disk_cache_dir: yara_cache_dir(),
            disk_cache_lock: Arc::new(Mutex::new(())),
            pending_disk_clear: Arc::new(AtomicBool::new(false)),
        }
    }

    #[cfg(test)]
    fn with_cache_dir(disk_cache_dir: Option<PathBuf>) -> Self {
        Self {
            cache: Arc::new(Mutex::new(None)),
            disk_cache_dir,
            disk_cache_lock: Arc::new(Mutex::new(())),
            pending_disk_clear: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Drops the cached compiled rule bundle on a background thread and schedules disk cache clearing.
    pub fn invalidate_cache(&self) {
        let old = self.cache.lock().expect("yara cache lock").take();
        if let Some(cached) = old {
            discard_in_background(cached.bundle);
        }
        self.pending_disk_clear.store(true, Ordering::Release);
    }

    /// Loads persisted selection state from the default platform path, falling back cleanly on missing/damaged files.
    pub fn load_selection_or_default() -> YaraRuleSelectionState {
        let Some(path) = yara_state_path() else {
            return YaraRuleSelectionState::default();
        };
        match Self::load_selection_from(&path) {
            Ok(state) => state,
            Err(YaraServiceError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => YaraRuleSelectionState::default(),
            Err(err) => {
                eprintln!("Failed to load YARA state from {}: {err}", path.display());
                backup_corrupted_state(&path);
                YaraRuleSelectionState::default()
            }
        }
    }

    /// Loads a [`YaraRuleSelectionState`] from an explicit TOML file path.
    pub fn load_selection_from(path: &Path) -> Result<YaraRuleSelectionState, YaraServiceError> {
        let content = fs::read_to_string(path)?;
        Ok(YaraRuleSelectionState::from_toml_str(&content)?)
    }

    /// Atomically saves a [`YaraRuleSelectionState`] to an explicit TOML file path.
    pub fn save_selection_to(path: &Path, state: &YaraRuleSelectionState) -> Result<(), YaraServiceError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let serialized = state.to_toml_string()?;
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
            return Err(YaraServiceError::Io(err));
        }
        if let Err(rename_err) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(YaraServiceError::Io(rename_err));
        }
        Ok(())
    }

    /// Schedules a debounced background save to the default `yara_state.toml` path.
    pub fn save_selection_async(state: YaraRuleSelectionState, cx: &App) {
        let Some(path) = yara_state_path() else {
            return;
        };
        let generation = YaraStateSaveCoordinator::global().begin_save();
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = YaraStateSaveCoordinator::global().save_generation(generation, &path, &state) {
                    eprintln!("Failed to save YARA state to {}: {err}", path.display());
                }
            })
            .detach();
    }

    /// Discovers `.yar`/`.yara` rule files from the configured sources on a background thread.
    pub fn discover_rule_tree(&self, sources: Vec<PathBuf>, cx: &App) -> Task<Vec<YaraRuleNode>> {
        let disk_cache_dir = self.disk_cache_dir.clone();
        let disk_cache_lock = Arc::clone(&self.disk_cache_lock);
        let pending_disk_clear = Arc::clone(&self.pending_disk_clear);
        cx.background_executor().spawn(async move {
            flush_pending_disk_clear(&disk_cache_lock, &pending_disk_clear, disk_cache_dir.as_deref());
            discover_rule_tree_sync(&sources)
        })
    }

    /// Measures current disk and memory compile cache usage on a background thread.
    pub fn inspect_cache_stats(&self, cx: &App) -> Task<YaraCacheStats> {
        let cache = Arc::clone(&self.cache);
        let disk_cache_dir = self.disk_cache_dir.clone();
        let disk_cache_lock = Arc::clone(&self.disk_cache_lock);
        let pending_disk_clear = Arc::clone(&self.pending_disk_clear);
        cx.background_executor().spawn(async move {
            flush_pending_disk_clear(&disk_cache_lock, &pending_disk_clear, disk_cache_dir.as_deref());
            let has_memory_cache = cache.lock().is_ok_and(|g| g.is_some());
            inspect_disk_cache_stats_sync(disk_cache_dir.as_deref(), &disk_cache_lock, has_memory_cache)
        })
    }

    /// Clears both in-memory and disk compile caches off the UI thread and returns updated stats.
    pub fn clear_cache_async(&self, cx: &App) -> Task<YaraCacheStats> {
        self.invalidate_cache();
        let cache = Arc::clone(&self.cache);
        let disk_cache_dir = self.disk_cache_dir.clone();
        let disk_cache_lock = Arc::clone(&self.disk_cache_lock);
        let pending_disk_clear = Arc::clone(&self.pending_disk_clear);
        cx.background_executor().spawn(async move {
            flush_pending_disk_clear(&disk_cache_lock, &pending_disk_clear, disk_cache_dir.as_deref());
            let has_memory_cache = cache.lock().is_ok_and(|g| g.is_some());
            inspect_disk_cache_stats_sync(disk_cache_dir.as_deref(), &disk_cache_lock, has_memory_cache)
        })
    }

    /// Prunes disk cache entries to fit within `max_mb` MiB on a background thread and returns updated stats.
    pub fn prune_disk_cache_to_limit(&self, max_mb: u64, cx: &App) -> Task<YaraCacheStats> {
        let cache = Arc::clone(&self.cache);
        let disk_cache_dir = self.disk_cache_dir.clone();
        let disk_cache_lock = Arc::clone(&self.disk_cache_lock);
        let pending_disk_clear = Arc::clone(&self.pending_disk_clear);
        let max_bytes = max_mb.saturating_mul(1024 * 1024);
        cx.background_executor().spawn(async move {
            flush_pending_disk_clear(&disk_cache_lock, &pending_disk_clear, disk_cache_dir.as_deref());
            if let Some(dir) = disk_cache_dir.as_deref() {
                let _guard = disk_cache_lock.lock().expect("yara disk cache lock");
                prune_disk_cache_to_budget(dir, MAX_DISK_CACHE_ENTRIES, max_bytes);
            }
            let has_memory_cache = cache.lock().is_ok_and(|g| g.is_some());
            inspect_disk_cache_stats_sync(disk_cache_dir.as_deref(), &disk_cache_lock, has_memory_cache)
        })
    }

    /// Compiles (or reuses cached compilation for) `enabled_files` and scans `buffer` on a background thread.
    #[allow(clippy::too_many_arguments)]
    pub fn scan_document(
        &self,
        enabled_files: Vec<PathBuf>,
        buffer: Buffer,
        scope: YaraScanScope,
        document_path: PathBuf,
        settings: YaraSettings,
        cancel: Arc<AtomicBool>,
        progress: Arc<YaraScanProgress>,
        cx: &App,
    ) -> Task<YaraScanResult> {
        let cache = Arc::clone(&self.cache);
        let disk_cache_dir = self.disk_cache_dir.clone();
        let disk_cache_lock = Arc::clone(&self.disk_cache_lock);
        let pending_disk_clear = Arc::clone(&self.pending_disk_clear);
        let max_disk_bytes = settings.disk_cache_max_mb.saturating_mul(1024 * 1024);
        cx.background_executor().spawn(async move {
            let (bundle, _outcome) = load_or_compile_bundle(
                &cache,
                disk_cache_dir.as_deref(),
                &disk_cache_lock,
                &pending_disk_clear,
                &enabled_files,
                &settings,
                &cancel,
                &progress,
                MAX_DISK_CACHE_ENTRIES,
                max_disk_bytes,
            );
            if cancel.load(Ordering::Relaxed) {
                progress.set_phase(YaraScanPhase::Idle, 0, 0);
                return YaraScanResult {
                    cancelled: true,
                    ..Default::default()
                };
            }

            let data_len = buffer.len();
            let (slice, base_offset) = match scope {
                YaraScanScope::FullDocument => (buffer.data(), 0),
                YaraScanScope::Selection(range) => {
                    let start = range.start.min(data_len);
                    let end = range.end.min(data_len).max(start);
                    (&buffer.data()[start..end], start)
                }
            };

            let ext_vars = settings.inject_file_ext_vars.then(|| YaraExternalVars::from_document_path(&document_path));

            progress.set_phase(YaraScanPhase::Scanning, 0, 1);
            let result = scan_compiled(
                &bundle,
                slice,
                base_offset,
                settings.scan_timeout_secs,
                settings.max_matches_per_pattern,
                ext_vars.as_ref(),
                Some(&cancel),
            );
            progress.set_phase(YaraScanPhase::Idle, 0, 0);
            result
        })
    }
}

fn next_temp_path(target: &Path) -> PathBuf {
    let nonce = TEMP_FILE_NONCE.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = target.file_name().and_then(|n| n.to_str()).unwrap_or(YARA_STATE_FILE_NAME);
    target.with_file_name(format!(".{file_name}.{pid}.{nonce}.tmp"))
}

fn display_name_for_path(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Synchronously walks `sources` and constructs a sorted, cycle-safe [`YaraRuleNode`] tree.
pub fn discover_rule_tree_sync(sources: &[PathBuf]) -> Vec<YaraRuleNode> {
    let mut roots = Vec::new();
    let mut seen_roots = HashSet::new();
    let mut total_files = 0usize;

    for raw_source in sources {
        if raw_source.as_os_str().is_empty() {
            continue;
        }
        let path = raw_source.canonicalize().unwrap_or_else(|_| raw_source.clone());
        if !seen_roots.insert(path.clone()) {
            continue;
        }
        let name = display_name_for_path(&path);
        match fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => {
                let mut visited_dirs = HashSet::new();
                visited_dirs.insert(path.clone());
                let mut children = Vec::new();
                walk_rule_dir(&path, 1, &mut visited_dirs, &mut total_files, &mut children);
                roots.push(YaraRuleNode::Folder {
                    name,
                    path,
                    is_root: true,
                    is_missing: false,
                    children,
                });
            }
            Ok(meta) if meta.is_file() => {
                if total_files < MAX_DISCOVERED_FILES {
                    total_files += 1;
                    roots.push(YaraRuleNode::File {
                        name,
                        path,
                        is_root: true,
                        is_missing: false,
                    });
                }
            }
            _ => {
                roots.push(YaraRuleNode::File {
                    name,
                    path,
                    is_root: true,
                    is_missing: true,
                });
            }
        }
    }

    sort_rule_nodes(&mut roots);
    roots
}

fn walk_rule_dir(dir: &Path, depth: usize, visited_dirs: &mut HashSet<PathBuf>, total_files: &mut usize, out: &mut Vec<YaraRuleNode>) {
    if depth > MAX_DISCOVERY_DEPTH || *total_files >= MAX_DISCOVERED_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        if *total_files >= MAX_DISCOVERED_FILES {
            break;
        }
        let entry_path = entry.path();
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        // Skip hidden files/directories (e.g. .git, .DS_Store).
        if name_str.starts_with('.') {
            continue;
        }

        let canonical = entry_path.canonicalize().unwrap_or_else(|_| entry_path.clone());
        let Ok(meta) = fs::metadata(&canonical) else {
            continue;
        };

        if meta.is_dir() {
            if !visited_dirs.insert(canonical.clone()) {
                continue;
            }
            let mut sub_children = Vec::new();
            walk_rule_dir(&canonical, depth + 1, visited_dirs, total_files, &mut sub_children);
            // Prune subdirectories that contain no .yar/.yara files.
            if !sub_children.is_empty() {
                out.push(YaraRuleNode::Folder {
                    name: name_str.into_owned(),
                    path: canonical,
                    is_root: false,
                    is_missing: false,
                    children: sub_children,
                });
            }
        } else if meta.is_file() && is_yara_rule_extension(&canonical) {
            *total_files += 1;
            out.push(YaraRuleNode::File {
                name: name_str.into_owned(),
                path: canonical,
                is_root: false,
                is_missing: false,
            });
        }
    }
}

fn fingerprint_files(files: &[PathBuf]) -> (Vec<FileFingerprint>, Vec<YaraCompileDiagnostic>) {
    let mut fingerprints = Vec::with_capacity(files.len());
    let mut diagnostics = Vec::new();
    let mut seen = HashSet::new();

    for raw in files {
        let canonical = raw.canonicalize().unwrap_or_else(|_| raw.clone());
        if !seen.insert(canonical.clone()) {
            continue;
        }
        match fs::metadata(&canonical) {
            Ok(meta) => {
                let mtime_nanos = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
                fingerprints.push(FileFingerprint {
                    path: canonical,
                    len: meta.len(),
                    mtime_nanos,
                });
            }
            Err(err) => {
                diagnostics.push(YaraCompileDiagnostic {
                    path: canonical,
                    severity: YaraDiagnosticSeverity::Error,
                    message: format!("Failed to read metadata: {err}"),
                });
            }
        }
    }

    fingerprints.sort_by(|a, b| a.path.cmp(&b.path));
    (fingerprints, diagnostics)
}

fn unique_namespace_for(path: &Path, seen: &mut HashMap<String, usize>) -> String {
    let base: String = path
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    let base = if base.is_empty() { "rule".to_string() } else { base };
    let count = seen.entry(base.clone()).or_insert(0);
    let current = *count;
    *count += 1;
    if current == 0 { base } else { format!("{base}_{current}") }
}

fn cache_file_path(cache_dir: &Path, key: &CompileCacheKey) -> PathBuf {
    cache_dir.join(format!("{}.{YARA_CACHE_FILE_EXTENSION}", key.cache_hash_hex()))
}

fn is_cache_artifact_name(name: &str) -> bool {
    name.ends_with(&format!(".{YARA_CACHE_FILE_EXTENSION}"))
        || (name.starts_with('.') && name.contains(&format!(".{YARA_CACHE_FILE_EXTENSION}.")) && name.ends_with(".tmp"))
}

fn flush_pending_disk_clear(disk_lock: &Mutex<()>, pending_clear: &AtomicBool, cache_dir: Option<&Path>) {
    if !pending_clear.swap(false, Ordering::AcqRel) {
        return;
    }
    let Some(dir) = cache_dir else {
        return;
    };
    let _guard = disk_lock.lock().expect("yara disk cache lock");
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            eprintln!("Failed to read YARA cache directory {}: {err}", dir.display());
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if is_cache_artifact_name(&name.to_string_lossy()) {
            let path = entry.path();
            if let Err(err) = fs::remove_file(&path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("Failed to remove YARA cache file {}: {err}", path.display());
            }
        }
    }
}

fn touch_cache_file(path: &Path) {
    if let Ok(file) = fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn try_load_from_disk_cache(cache_dir: &Path, disk_lock: &Mutex<()>, key: &CompileCacheKey, progress: &YaraScanProgress) -> Option<CompiledYaraBundle> {
    let path = cache_file_path(cache_dir, key);
    let bytes = {
        let _guard = disk_lock.lock().expect("yara disk cache lock");
        match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(err) => {
                eprintln!("Failed to read YARA cache file {}: {err}", path.display());
                return None;
            }
        }
    };

    progress.set_phase(YaraScanPhase::LoadingCache, 0, key.files.len());
    match CompiledYaraBundle::from_cache_bytes(&bytes) {
        Ok(bundle) => {
            let _guard = disk_lock.lock().expect("yara disk cache lock");
            touch_cache_file(&path);
            Some(bundle)
        }
        Err(err) => {
            eprintln!("Failed to load YARA cache file {}: {err}", path.display());
            let _guard = disk_lock.lock().expect("yara disk cache lock");
            let _ = fs::remove_file(&path);
            None
        }
    }
}

fn prune_disk_cache(cache_dir: &Path, keep_path: &Path, max_entries: usize, max_total_bytes: u64) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };

    let mut keep_size = fs::metadata(keep_path).map_or(0, |m| m.len());
    let mut keep_count = if fs::metadata(keep_path).is_ok() { 1usize } else { 0usize };
    let mut others = Vec::new();
    let ext = format!(".{YARA_CACHE_FILE_EXTENSION}");

    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep_path {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.ends_with(&ext) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        others.push((path, meta.len(), mtime));
    }

    // Newest first so older entries are evicted when limits are exceeded.
    others.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    for (path, len, _) in others {
        let within_count = keep_count < max_entries;
        let within_bytes = keep_size.saturating_add(len) <= max_total_bytes;
        if within_count && within_bytes {
            keep_count += 1;
            keep_size = keep_size.saturating_add(len);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

fn inspect_disk_cache_stats_sync(cache_dir: Option<&Path>, disk_lock: &Mutex<()>, has_memory_cache: bool) -> YaraCacheStats {
    let Some(dir) = cache_dir else {
        return YaraCacheStats {
            disk_bytes: 0,
            disk_files: 0,
            has_memory_cache,
        };
    };
    let _guard = disk_lock.lock().expect("yara disk cache lock");
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return YaraCacheStats {
                disk_bytes: 0,
                disk_files: 0,
                has_memory_cache,
            };
        }
        Err(err) => {
            eprintln!("Failed to inspect YARA cache directory {}: {err}", dir.display());
            return YaraCacheStats {
                disk_bytes: 0,
                disk_files: 0,
                has_memory_cache,
            };
        }
    };
    let ext = format!(".{YARA_CACHE_FILE_EXTENSION}");
    let mut disk_bytes = 0u64;
    let mut disk_files = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().ends_with(&ext) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            disk_bytes = disk_bytes.saturating_add(meta.len());
            disk_files += 1;
        }
    }
    YaraCacheStats {
        disk_bytes,
        disk_files,
        has_memory_cache,
    }
}

fn prune_disk_cache_to_budget(cache_dir: &Path, max_entries: usize, max_total_bytes: u64) {
    let entries = match fs::read_dir(cache_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(err) => {
            eprintln!("Failed to read YARA cache directory {}: {err}", cache_dir.display());
            return;
        }
    };

    let ext = format!(".{YARA_CACHE_FILE_EXTENSION}");
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().ends_with(&ext) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let path = entry.path();
        if max_total_bytes == 0 {
            let _ = fs::remove_file(&path);
            continue;
        }
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        files.push((path, meta.len(), mtime));
    }

    if max_total_bytes == 0 {
        return;
    }

    // Newest first so older entries are evicted when limits are exceeded.
    files.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    let mut kept_count = 0usize;
    let mut kept_bytes = 0u64;
    for (path, len, _) in files {
        let within_count = kept_count < max_entries;
        let within_bytes = kept_bytes.saturating_add(len) <= max_total_bytes;
        if within_count && within_bytes {
            kept_count += 1;
            kept_bytes = kept_bytes.saturating_add(len);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

fn save_to_disk_cache(cache_dir: &Path, disk_lock: &Mutex<()>, key: &CompileCacheKey, bundle: &CompiledYaraBundle, max_entries: usize, max_total_bytes: u64) {
    if max_total_bytes == 0 {
        return;
    }
    let serialized = match bundle.to_cache_bytes() {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("Failed to serialize YARA compiled bundle for cache: {err}");
            return;
        }
    };
    if serialized.len() as u64 > max_total_bytes {
        eprintln!(
            "Skipping YARA disk cache write: entry size ({} bytes) exceeds configured limit ({max_total_bytes} bytes)",
            serialized.len()
        );
        return;
    }

    let target_path = cache_file_path(cache_dir, key);
    let _guard = disk_lock.lock().expect("yara disk cache lock");
    if let Err(err) = fs::create_dir_all(cache_dir) {
        eprintln!("Failed to create YARA cache directory {}: {err}", cache_dir.display());
        return;
    }
    let temp_path = next_temp_path(&target_path);
    let write_result = (|| -> std::io::Result<()> {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
        file.write_all(&serialized)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&temp_path);
        eprintln!("Failed to write YARA cache temp file {}: {err}", temp_path.display());
        return;
    }
    if let Err(rename_err) = fs::rename(&temp_path, &target_path) {
        let retried = if target_path.exists() {
            let _ = fs::remove_file(&target_path);
            fs::rename(&temp_path, &target_path)
        } else {
            Err(rename_err)
        };
        if let Err(err) = retried {
            let _ = fs::remove_file(&temp_path);
            eprintln!("Failed to finalize YARA cache file {}: {err}", target_path.display());
            return;
        }
    }

    prune_disk_cache(cache_dir, &target_path, max_entries, max_total_bytes);
}

#[allow(clippy::too_many_arguments)]
fn load_or_compile_bundle(
    cache: &Mutex<Option<CachedCompiledRules>>,
    disk_cache_dir: Option<&Path>,
    disk_cache_lock: &Mutex<()>,
    pending_disk_clear: &AtomicBool,
    enabled_files: &[PathBuf],
    settings: &YaraSettings,
    cancel: &AtomicBool,
    progress: &YaraScanProgress,
    max_disk_entries: usize,
    max_disk_bytes: u64,
) -> (Arc<CompiledYaraBundle>, CacheLookupOutcome) {
    flush_pending_disk_clear(disk_cache_lock, pending_disk_clear, disk_cache_dir);

    let (fingerprints, meta_diagnostics) = fingerprint_files(enabled_files);
    if fingerprints.is_empty() {
        let skipped = meta_diagnostics.len();
        return (Arc::new(CompiledYaraBundle::empty(meta_diagnostics, skipped)), CacheLookupOutcome::Compiled);
    }

    let key = CompileCacheKey {
        files: fingerprints,
        relaxed_re_syntax: settings.relaxed_re_syntax,
        inject_file_ext_vars: settings.inject_file_ext_vars,
    };

    // Only reuse cache when metadata read had no new errors (so missing files are always reported cleanly).
    if meta_diagnostics.is_empty()
        && let Ok(guard) = cache.lock()
        && let Some(cached) = guard.as_ref()
        && cached.key == key
    {
        return (Arc::clone(&cached.bundle), CacheLookupOutcome::MemoryHit);
    }

    if cancel.load(Ordering::Relaxed) {
        return (Arc::new(CompiledYaraBundle::empty(Vec::new(), 0)), CacheLookupOutcome::Compiled);
    }

    if meta_diagnostics.is_empty()
        && max_disk_bytes > 0
        && let Some(dir) = disk_cache_dir
        && let Some(bundle) = try_load_from_disk_cache(dir, disk_cache_lock, &key, progress)
    {
        let bundle = Arc::new(bundle);
        if !cancel.load(Ordering::Relaxed) {
            let old = cache.lock().expect("yara cache lock").replace(CachedCompiledRules {
                key,
                bundle: Arc::clone(&bundle),
            });
            if let Some(prev) = old {
                discard_in_background(prev.bundle);
            }
        }
        return (bundle, CacheLookupOutcome::DiskHit);
    }

    let total = key.files.len();
    progress.set_phase(YaraScanPhase::Reading, 0, total);
    let mut sources = Vec::with_capacity(total);
    let meta_diagnostics_empty = meta_diagnostics.is_empty();
    let mut read_diagnostics = meta_diagnostics;
    let mut read_skipped = read_diagnostics.len();
    let mut ns_counts = HashMap::new();

    for (idx, fp) in key.files.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return (Arc::new(CompiledYaraBundle::empty(Vec::new(), 0)), CacheLookupOutcome::Compiled);
        }
        progress.set_phase(YaraScanPhase::Reading, idx + 1, total);
        match fs::read_to_string(&fp.path) {
            Ok(content) => {
                let namespace = unique_namespace_for(&fp.path, &mut ns_counts);
                sources.push(YaraSourceInput {
                    path: fp.path.clone(),
                    namespace,
                    content,
                });
            }
            Err(err) => {
                read_skipped += 1;
                read_diagnostics.push(YaraCompileDiagnostic {
                    path: fp.path.clone(),
                    severity: YaraDiagnosticSeverity::Error,
                    message: format!("Failed to read rule file: {err}"),
                });
            }
        }
    }

    let had_read_errors = !meta_diagnostics_empty || read_skipped > 0;

    progress.set_phase(YaraScanPhase::Compiling, 0, sources.len());
    let compile_opts = YaraCompileOptions {
        relaxed_re_syntax: settings.relaxed_re_syntax,
        inject_file_ext_vars: settings.inject_file_ext_vars,
        allow_includes: true,
    };
    let mut bundle = compile_sources(&sources, &compile_opts, Some(cancel));
    if !read_diagnostics.is_empty() {
        bundle.diagnostics.splice(0..0, read_diagnostics);
        bundle.skipped_file_count = bundle.skipped_file_count.saturating_add(read_skipped);
    }
    let bundle = Arc::new(bundle);

    if !cancel.load(Ordering::Relaxed) {
        let old = cache.lock().expect("yara cache lock").replace(CachedCompiledRules {
            key: key.clone(),
            bundle: Arc::clone(&bundle),
        });
        if let Some(prev) = old {
            discard_in_background(prev.bundle);
        }
        if !had_read_errors
            && max_disk_bytes > 0
            && bundle.has_rules()
            && let Some(dir) = disk_cache_dir
        {
            save_to_disk_cache(dir, disk_cache_lock, &key, &bundle, max_disk_entries, max_disk_bytes);
        }
    }

    (bundle, CacheLookupOutcome::Compiled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let path = std::env::temp_dir().join(format!("xvw_yara_svc_{label}_{}_{nanos}", std::process::id()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn discover_rule_tree_filters_extensions_skips_hidden_and_marks_missing() {
        let tmp = TempDir::new("discover");
        let rules_dir = tmp.path.join("rules");
        let nested = rules_dir.join("cat");
        let empty_sub = rules_dir.join("empty_sub");
        let git_dir = rules_dir.join(".git");
        fs::create_dir_all(&nested).expect("nested");
        fs::create_dir_all(&empty_sub).expect("empty");
        fs::create_dir_all(&git_dir).expect("git");

        let r1 = rules_dir.join("root.yar");
        let r2 = nested.join("nested.YARA");
        fs::write(&r1, "rule a { condition: true }").expect("write r1");
        fs::write(&r2, "rule b { condition: true }").expect("write r2");
        fs::write(rules_dir.join("readme.md"), "not a rule").expect("write readme");
        fs::write(git_dir.join("ignored.yar"), "rule ign { condition: true }").expect("write git rule");
        let missing = tmp.path.join("does_not_exist.yar");

        let tree = discover_rule_tree_sync(&[rules_dir.clone(), missing.clone()]);
        assert_eq!(tree.len(), 2);

        let folder = &tree[0];
        assert_eq!(folder.name(), "rules");
        assert!(!folder.is_missing());
        if let YaraRuleNode::Folder { children, .. } = folder {
            // empty_sub, .git, and readme.md are excluded; cat/ comes before root.yar.
            assert_eq!(children.len(), 2);
            assert_eq!(children[0].name(), "cat");
            assert_eq!(children[1].name(), "root.yar");
        } else {
            panic!("expected folder node");
        }

        assert!(tree[1].is_missing());
        assert_eq!(tree[1].name(), "does_not_exist.yar");
    }

    #[test]
    fn selection_state_saves_and_loads_atomically() {
        let tmp = TempDir::new("state");
        let state_file = tmp.path.join("yara_state.toml");
        let mut state = YaraRuleSelectionState::default();
        state.folder_states.insert(PathBuf::from("/rules/a"), false);
        state.file_states.insert(PathBuf::from("/rules/a/keep.yar"), true);

        YaraService::save_selection_to(&state_file, &state).expect("save selection");
        let loaded = YaraService::load_selection_from(&state_file).expect("load selection");
        assert_eq!(loaded, state);
    }

    #[test]
    fn compile_cache_reuses_unchanged_and_recompiles_after_change() {
        let tmp = TempDir::new("cache");
        let cache_dir = tmp.path.join("yara_cache");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule first { strings: $a = "ONE" condition: $a }"#).expect("write first");

        let cache = Mutex::new(None);
        let disk_lock = Mutex::new(());
        let pending_clear = AtomicBool::new(false);
        let settings = YaraSettings::default();
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();

        let (bundle1, outcome1) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome1, CacheLookupOutcome::Compiled);
        assert!(bundle1.has_rules());

        let (bundle2, outcome2) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome2, CacheLookupOutcome::MemoryHit);
        assert!(Arc::ptr_eq(&bundle1, &bundle2));

        // Change rule content with a different byte length so fingerprint is guaranteed to differ
        // even on coarse filesystem timestamp granularity.
        fs::write(&rule_path, r#"rule second_rule { strings: $b = "TWO_BYTES" condition: $b }"#).expect("write second");

        let (bundle3, outcome3) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome3, CacheLookupOutcome::Compiled);
        assert!(!Arc::ptr_eq(&bundle1, &bundle3));

        let res = scan_compiled(&bundle3, b"..TWO_BYTES..", 0, 10, 100, None, None);
        assert_eq!(res.rules.len(), 1);
        assert_eq!(res.rules[0].identifier, "second_rule");
    }

    #[test]
    fn disk_cache_persists_across_memory_cache_reset_and_recompiles_after_file_change() {
        let tmp = TempDir::new("disk_persist");
        let cache_dir = tmp.path.join("yara_cache");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule first { strings: $a = "ALPHA" condition: $a }"#).expect("write rule");

        let settings = YaraSettings::default();
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();
        let disk_lock = Mutex::new(());
        let pending_clear = AtomicBool::new(false);

        let cache1 = Mutex::new(None);
        let (bundle1, outcome1) = load_or_compile_bundle(
            &cache1,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome1, CacheLookupOutcome::Compiled);
        assert!(bundle1.has_rules());

        // Simulate app restart with a fresh in-memory cache pointing to the same disk cache dir.
        let cache2 = Mutex::new(None);
        let (bundle2, outcome2) = load_or_compile_bundle(
            &cache2,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome2, CacheLookupOutcome::DiskHit);
        let res2 = scan_compiled(&bundle2, b"..ALPHA..", 0, 10, 100, None, None);
        assert_eq!(res2.rules.len(), 1);
        assert_eq!(res2.rules[0].identifier, "first");

        // Second lookup in the same session should hit memory.
        let (bundle3, outcome3) = load_or_compile_bundle(
            &cache2,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome3, CacheLookupOutcome::MemoryHit);
        assert!(Arc::ptr_eq(&bundle2, &bundle3));

        // Modifying the rule file invalidates the cache key and triggers recompilation.
        fs::write(&rule_path, r#"rule updated_rule { strings: $a = "BETA_LONG" condition: $a }"#).expect("update rule");
        let (bundle4, outcome4) = load_or_compile_bundle(
            &cache2,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome4, CacheLookupOutcome::Compiled);
        let res4 = scan_compiled(&bundle4, b"xxBETA_LONGxx", 0, 10, 100, None, None);
        assert_eq!(res4.rules.len(), 1);
        assert_eq!(res4.rules[0].identifier, "updated_rule");
    }

    #[test]
    fn disk_cache_recovers_from_corrupted_file() {
        let tmp = TempDir::new("disk_corrupt");
        let cache_dir = tmp.path.join("yara_cache");
        fs::create_dir_all(&cache_dir).expect("create cache dir");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule ok { strings: $a = "GAMMA" condition: $a }"#).expect("write rule");

        let settings = YaraSettings::default();
        let (fps, _) = fingerprint_files(std::slice::from_ref(&rule_path));
        let key = CompileCacheKey {
            files: fps,
            relaxed_re_syntax: settings.relaxed_re_syntax,
            inject_file_ext_vars: settings.inject_file_ext_vars,
        };
        let target = cache_file_path(&cache_dir, &key);
        fs::write(&target, b"not a valid cache file").expect("write corrupt cache");

        let cache = Mutex::new(None);
        let disk_lock = Mutex::new(());
        let pending_clear = AtomicBool::new(false);
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();

        let (bundle1, outcome1) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome1, CacheLookupOutcome::Compiled);
        assert!(bundle1.has_rules());
        assert!(target.exists());

        // Subsequent cold start must now load the freshly rewritten valid cache.
        let cache2 = Mutex::new(None);
        let (_, outcome2) = load_or_compile_bundle(
            &cache2,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome2, CacheLookupOutcome::DiskHit);
    }

    #[test]
    fn invalidate_cache_clears_both_memory_and_disk_cache() {
        let tmp = TempDir::new("invalidate");
        let cache_dir = tmp.path.join("yara_cache");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule keep { strings: $a = "DELTA" condition: $a }"#).expect("write rule");

        let service = YaraService::with_cache_dir(Some(cache_dir.clone()));
        let settings = YaraSettings::default();
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();

        let (_, outcome1) = load_or_compile_bundle(
            &service.cache,
            service.disk_cache_dir.as_deref(),
            &service.disk_cache_lock,
            &service.pending_disk_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome1, CacheLookupOutcome::Compiled);
        assert_eq!(
            fs::read_dir(&cache_dir)
                .expect("read cache dir")
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_string_lossy().ends_with(".yrxcache"))
                .count(),
            1
        );

        service.invalidate_cache();
        assert!(service.cache.lock().expect("cache lock").is_none());

        let (_, outcome2) = load_or_compile_bundle(
            &service.cache,
            service.disk_cache_dir.as_deref(),
            &service.disk_cache_lock,
            &service.pending_disk_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome2, CacheLookupOutcome::Compiled);
    }

    #[test]
    fn disk_cache_pruning_enforces_entry_and_size_limits() {
        let tmp = TempDir::new("prune");
        let cache_dir = tmp.path.join("yara_cache");
        fs::create_dir_all(&cache_dir).expect("create cache dir");

        let base = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let make_file = |name: &str, size: usize, secs_offset: u64| {
            let path = cache_dir.join(name);
            let file = fs::File::create(&path).expect("create file");
            file.set_len(size as u64).expect("set len");
            file.set_modified(base + std::time::Duration::from_secs(secs_offset)).expect("set mtime");
            path
        };

        let oldest = make_file("a_old.yrxcache", 10, 1);
        let middle = make_file("b_mid.yrxcache", 10, 2);
        let newer = make_file("c_new.yrxcache", 10, 3);
        let keep = make_file("d_keep.yrxcache", 10, 4);
        let unrelated = make_file("keep_me.txt", 10, 0);

        prune_disk_cache(&cache_dir, &keep, 2, 100);
        assert!(!oldest.exists());
        assert!(!middle.exists());
        assert!(newer.exists());
        assert!(keep.exists());
        assert!(unrelated.exists());

        // Size limit keeps `keep` plus newest entries that fit within total byte budget.
        let big = make_file("e_big.yrxcache", 50, 5);
        prune_disk_cache(&cache_dir, &keep, 10, 25);
        assert!(!big.exists());
        assert!(newer.exists());
        assert!(keep.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn yara_cache_dir_lives_under_config_dir() {
        let state_path = yara_state_path();
        let cache_dir = yara_cache_dir();
        if let (Some(state), Some(cache)) = (state_path, cache_dir) {
            assert_eq!(cache.parent(), state.parent());
            assert_eq!(cache.file_name().and_then(|n| n.to_str()), Some("yara_cache"));
        }
    }

    #[test]
    fn disk_cache_disabled_when_limit_is_zero() {
        let tmp = TempDir::new("disk_disabled");
        let cache_dir = tmp.path.join("yara_cache");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule zero_lim { strings: $a = "ZERO" condition: $a }"#).expect("write rule");

        let cache = Mutex::new(None);
        let disk_lock = Mutex::new(());
        let pending_clear = AtomicBool::new(false);
        let settings = YaraSettings::default();
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();

        let (_, outcome1) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            0,
        );
        assert_eq!(outcome1, CacheLookupOutcome::Compiled);
        assert!(!cache_dir.exists());

        // Same session still hits memory cache.
        let (_, outcome2) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            0,
        );
        assert_eq!(outcome2, CacheLookupOutcome::MemoryHit);

        // Fresh memory cache with limit=0 must skip disk read even if a file exists.
        let cache2 = Mutex::new(None);
        let (_, outcome3) = load_or_compile_bundle(
            &cache2,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            MAX_DISK_CACHE_TOTAL_BYTES,
        );
        assert_eq!(outcome3, CacheLookupOutcome::Compiled);
        assert!(cache_dir.exists());

        let cache3 = Mutex::new(None);
        let (_, outcome4) = load_or_compile_bundle(
            &cache3,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            0,
        );
        assert_eq!(outcome4, CacheLookupOutcome::Compiled);
    }

    #[test]
    fn inspect_disk_cache_stats_and_prune_to_budget() {
        let tmp = TempDir::new("stats_prune");
        let cache_dir = tmp.path.join("yara_cache");
        let disk_lock = Mutex::new(());

        // Missing directory reports zero bytes/files.
        let empty = inspect_disk_cache_stats_sync(Some(&cache_dir), &disk_lock, true);
        assert_eq!(
            empty,
            YaraCacheStats {
                disk_bytes: 0,
                disk_files: 0,
                has_memory_cache: true,
            }
        );

        fs::create_dir_all(&cache_dir).expect("create cache dir");
        let base = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let make_file = |name: &str, size: u64, secs_offset: u64| {
            let path = cache_dir.join(name);
            let file = fs::File::create(&path).expect("create file");
            file.set_len(size).expect("set len");
            file.set_modified(base + std::time::Duration::from_secs(secs_offset)).expect("set mtime");
            path
        };

        let old = make_file("old.yrxcache", 40, 1);
        let mid = make_file("mid.yrxcache", 30, 2);
        let new = make_file("new.yrxcache", 20, 3);
        let unrelated = make_file("notes.txt", 100, 4);

        let stats = inspect_disk_cache_stats_sync(Some(&cache_dir), &disk_lock, false);
        assert_eq!(
            stats,
            YaraCacheStats {
                disk_bytes: 90,
                disk_files: 3,
                has_memory_cache: false,
            }
        );

        // Budget of 55 bytes keeps `new` (20) and `mid` (30), evicts `old` (40), preserves `notes.txt`.
        prune_disk_cache_to_budget(&cache_dir, MAX_DISK_CACHE_ENTRIES, 55);
        assert!(!old.exists());
        assert!(mid.exists());
        assert!(new.exists());
        assert!(unrelated.exists());

        // Budget of 0 removes all `.yrxcache` files while preserving unrelated files.
        prune_disk_cache_to_budget(&cache_dir, MAX_DISK_CACHE_ENTRIES, 0);
        assert!(!mid.exists());
        assert!(!new.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn oversized_bundle_is_not_saved_when_exceeding_budget() {
        let tmp = TempDir::new("oversized");
        let cache_dir = tmp.path.join("yara_cache");
        let rule_path = tmp.path.join("sample.yar");
        fs::write(&rule_path, r#"rule big { strings: $a = "BIG_PAYLOAD" condition: $a }"#).expect("write rule");

        let cache = Mutex::new(None);
        let disk_lock = Mutex::new(());
        let pending_clear = AtomicBool::new(false);
        let settings = YaraSettings::default();
        let cancel = AtomicBool::new(false);
        let progress = YaraScanProgress::default();

        // A 1-byte budget is smaller than any serialized rule bundle.
        let (bundle, outcome) = load_or_compile_bundle(
            &cache,
            Some(&cache_dir),
            &disk_lock,
            &pending_clear,
            std::slice::from_ref(&rule_path),
            &settings,
            &cancel,
            &progress,
            MAX_DISK_CACHE_ENTRIES,
            1,
        );
        assert_eq!(outcome, CacheLookupOutcome::Compiled);
        assert!(bundle.has_rules());
        assert!(!cache_dir.exists());
    }
}
