use crate::core::bookmark::{BookmarkFile, BookmarkItem, BookmarkYamlError};
use gpui_kit::App;
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const APPLICATION_CONFIG_DIRECTORY: &str = "xvw";
const BOOKMARKS_DIRECTORY: &str = "bookmarks";
const BOOKMARK_FILE_EXTENSION: &str = "yaml";
const BOOKMARK_STORAGE_KEY_DOMAIN: &[u8] = b"xvw-bookmark-path-v1\0";

static TEMP_FILE_NONCE: AtomicU64 = AtomicU64::new(0);
static SAVE_COORDINATOR: OnceLock<BookmarkSaveCoordinator> = OnceLock::new();

struct PendingBookmarkSave {
    generation: u64,
    doc_path: PathBuf,
    items: Vec<BookmarkItem>,
}

/// Serializes per-file bookmark persistence so superseded writes are skipped and rapid
/// close/reopen or quit observes the latest in-memory bookmark snapshot.
///
/// Lock hierarchy: always acquire `io_lock` before `pending` (never acquire `io_lock`
/// while holding `pending`).
pub(crate) struct BookmarkSaveCoordinator {
    next_generation: AtomicU64,
    pending: Mutex<HashMap<PathBuf, PendingBookmarkSave>>,
    io_lock: Mutex<()>,
}

impl BookmarkSaveCoordinator {
    fn new() -> Self {
        Self {
            next_generation: AtomicU64::new(0),
            pending: Mutex::new(HashMap::new()),
            io_lock: Mutex::new(()),
        }
    }

    pub(crate) fn global() -> &'static Self {
        SAVE_COORDINATOR.get_or_init(Self::new)
    }

    pub(crate) fn enqueue(&self, storage_path: PathBuf, doc_path: PathBuf, items: Vec<BookmarkItem>) -> u64 {
        let generation = self.next_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let mut pending = self.pending.lock().expect("bookmarks pending lock");
        pending.insert(storage_path, PendingBookmarkSave { generation, doc_path, items });
        generation
    }

    pub(crate) fn pending_snapshot(&self, storage_path: &Path) -> Option<Vec<BookmarkItem>> {
        let pending = self.pending.lock().expect("bookmarks pending lock");
        pending.get(storage_path).map(|entry| entry.items.clone())
    }

    pub(crate) fn save_generation(&self, storage_path: &Path, generation: u64) -> Result<bool, BookmarkServiceError> {
        let _io_guard = self.io_lock.lock().expect("bookmarks save lock");
        let (doc_path, items) = {
            let pending = self.pending.lock().expect("bookmarks pending lock");
            let Some(entry) = pending.get(storage_path) else {
                return Ok(false);
            };
            if entry.generation != generation {
                return Ok(false);
            }
            (entry.doc_path.clone(), entry.items.clone())
        };
        let result = BookmarkService::save_persisted_to(storage_path, &doc_path, &items);
        {
            let mut pending = self.pending.lock().expect("bookmarks pending lock");
            if pending.get(storage_path).is_some_and(|entry| entry.generation == generation) {
                pending.remove(storage_path);
            }
        }
        result.map(|()| true)
    }

    pub(crate) fn flush_all_pending(&self) -> Vec<(PathBuf, BookmarkServiceError)> {
        if self.pending.lock().expect("bookmarks pending lock").is_empty() {
            return Vec::new();
        }
        let _io_guard = self.io_lock.lock().expect("bookmarks save lock");
        let snapshot: Vec<(PathBuf, u64, PathBuf, Vec<BookmarkItem>)> = {
            let pending = self.pending.lock().expect("bookmarks pending lock");
            pending
                .iter()
                .map(|(storage_path, entry)| (storage_path.clone(), entry.generation, entry.doc_path.clone(), entry.items.clone()))
                .collect()
        };
        let mut errors = Vec::new();
        for (storage_path, generation, doc_path, items) in snapshot {
            if let Err(err) = BookmarkService::save_persisted_to(&storage_path, &doc_path, &items) {
                errors.push((storage_path.clone(), err));
            }
            let mut pending = self.pending.lock().expect("bookmarks pending lock");
            if pending.get(&storage_path).is_some_and(|entry| entry.generation == generation) {
                pending.remove(&storage_path);
            }
        }
        errors
    }
}

/// Typed errors returned by [`BookmarkService`] file I/O and YAML operations.
#[derive(Debug)]
pub enum BookmarkServiceError {
    Io(std::io::Error),
    Yaml(BookmarkYamlError),
}

impl std::fmt::Display for BookmarkServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for BookmarkServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Yaml(err) => Some(err),
        }
    }
}

impl From<std::io::Error> for BookmarkServiceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<BookmarkYamlError> for BookmarkServiceError {
    fn from(value: BookmarkYamlError) -> Self {
        Self::Yaml(value)
    }
}

/// Returns the platform-specific config directory for persisted bookmarks (`<config_dir>/xvw/bookmarks`).
pub fn bookmarks_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join(APPLICATION_CONFIG_DIRECTORY).join(BOOKMARKS_DIRECTORY))
}

/// Registers a synchronous quit flush so pending bookmark edits are retained on rapid exit.
pub fn register_quit_handler(cx: &App) {
    cx.on_app_quit(|_cx| async move {
        for (path, err) in BookmarkSaveCoordinator::global().flush_all_pending() {
            eprintln!("Failed to save bookmarks to {}: {err}", path.display());
        }
    })
    .detach();
}

fn backup_corrupted_bookmarks(path: &Path) {
    let backup = path.with_extension("yaml.bak");
    if let Err(err) = fs::copy(path, &backup) {
        eprintln!("Failed to back up corrupted bookmarks file {}: {err}", path.display());
    }
}

fn next_temp_path(path: &Path) -> PathBuf {
    let nonce = TEMP_FILE_NONCE.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(
        ".{}.tmp.{}.{nonce}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("bookmarks.yaml"),
        std::process::id(),
    );
    path.with_file_name(temp_name)
}

/// Service for bookmark persistence and file I/O operations.
pub struct BookmarkService;

impl BookmarkService {
    /// Returns the platform-specific config directory for persisted bookmarks.
    pub fn bookmarks_dir() -> Option<PathBuf> {
        bookmarks_dir()
    }

    /// Computes the stable hex storage key for a document path using domain-separated SHA-256.
    pub fn storage_key_for_path(doc_path: &Path) -> String {
        let mut hasher = Sha256::new();
        hasher.update(BOOKMARK_STORAGE_KEY_DOMAIN);
        hasher.update(doc_path.as_os_str().as_encoded_bytes());
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{byte:02x}");
        }
        hex
    }

    /// Resolves the persisted YAML path inside `bookmarks_dir` for `doc_path`.
    pub fn storage_path_in(bookmarks_dir: &Path, doc_path: &Path) -> PathBuf {
        bookmarks_dir.join(format!("{}.{BOOKMARK_FILE_EXTENSION}", Self::storage_key_for_path(doc_path)))
    }

    /// Atomically persists bookmarks for `doc_path` to `storage_path`, or removes `storage_path`
    /// when `bookmarks` is empty (without creating parent directories).
    pub fn save_persisted_to(storage_path: &Path, doc_path: &Path, bookmarks: &[BookmarkItem]) -> Result<(), BookmarkServiceError> {
        if bookmarks.is_empty() {
            return match fs::remove_file(storage_path) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(BookmarkServiceError::Io(err)),
            };
        }

        if let Some(parent) = storage_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }

        let yaml = BookmarkFile::to_yaml(bookmarks, Some(doc_path))?;
        let temp_path = next_temp_path(storage_path);
        let write_result = (|| -> std::io::Result<()> {
            use std::io::Write as _;
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
            file.write_all(yaml.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&temp_path);
            return Err(BookmarkServiceError::Io(err));
        }

        if let Err(rename_err) = fs::rename(&temp_path, storage_path) {
            // Windows does not always allow renaming over an existing file; fall back to direct copy.
            if let Err(write_err) = fs::copy(&temp_path, storage_path) {
                let _ = fs::remove_file(&temp_path);
                return Err(BookmarkServiceError::Io(if write_err.kind() == std::io::ErrorKind::Other {
                    rename_err
                } else {
                    write_err
                }));
            }
            let _ = fs::remove_file(&temp_path);
        }
        Ok(())
    }

    /// Loads persisted bookmarks for `doc_path` from `bookmarks_dir`, checking the global save
    /// coordinator first so rapid close-and-reopen sees unflushed updates.
    pub fn load_for_document_in(bookmarks_dir: &Path, doc_path: &Path) -> Vec<BookmarkItem> {
        Self::load_for_document_in_with_coordinator(bookmarks_dir, doc_path, BookmarkSaveCoordinator::global())
    }

    fn load_for_document_in_with_coordinator(bookmarks_dir: &Path, doc_path: &Path, coordinator: &BookmarkSaveCoordinator) -> Vec<BookmarkItem> {
        let storage_path = Self::storage_path_in(bookmarks_dir, doc_path);
        if let Some(items) = coordinator.pending_snapshot(&storage_path) {
            return items;
        }
        match Self::import_from_file(&storage_path) {
            Ok(items) => items,
            Err(BookmarkServiceError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(err) => {
                eprintln!("Failed to load bookmarks from {}: {err}", storage_path.display());
                backup_corrupted_bookmarks(&storage_path);
                Vec::new()
            }
        }
    }

    /// Enqueues a bookmark save and writes it asynchronously on the background executor.
    pub fn save_for_document_in_async(bookmarks_dir: PathBuf, doc_path: PathBuf, items: Vec<BookmarkItem>, cx: &App) {
        let storage_path = Self::storage_path_in(&bookmarks_dir, &doc_path);
        let coordinator = BookmarkSaveCoordinator::global();
        let generation = coordinator.enqueue(storage_path.clone(), doc_path, items);
        cx.background_executor()
            .spawn(async move {
                if let Err(err) = coordinator.save_generation(&storage_path, generation) {
                    eprintln!("Failed to save bookmarks to {}: {err}", storage_path.display());
                }
            })
            .detach();
    }

    /// Saves bookmarks to a YAML file on disk.
    pub fn export_to_file(path: &Path, bookmarks: &[BookmarkItem], doc_path: Option<&Path>) -> Result<(), BookmarkServiceError> {
        let yaml = BookmarkFile::to_yaml(bookmarks, doc_path)?;
        fs::write(path, yaml)?;
        Ok(())
    }

    /// Loads bookmarks from a YAML file on disk.
    pub fn import_from_file(path: &Path) -> Result<Vec<BookmarkItem>, BookmarkServiceError> {
        let content = fs::read_to_string(path)?;
        Ok(BookmarkFile::from_yaml(&content)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::bookmark::BookmarkColor;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempFileGuard(PathBuf);

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock must be after the Unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("xvw-bookmark-dir-{label}-{}-{nonce}", std::process::id()));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temporary_path(label: &str) -> TempFileGuard {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("xvw-bookmark-service-{label}-{}-{nonce}.yaml", std::process::id()));
        TempFileGuard(path)
    }

    #[test]
    fn test_bookmark_service_round_trip() {
        let guard = temporary_path("roundtrip");
        let path = &guard.0;

        let items = vec![
            BookmarkItem::new(10, 4, BookmarkColor::Green, "Header"),
            BookmarkItem::new(100, 20, BookmarkColor::Blue, "Payload"),
        ];

        BookmarkService::export_to_file(path, &items, Some(Path::new("test.bin"))).expect("export");
        let loaded = BookmarkService::import_from_file(path).expect("import");

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].offset, 10);
        assert_eq!(loaded[0].size, 4);
        assert_eq!(loaded[0].comment, "Header");
        assert_eq!(loaded[1].offset, 100);
    }

    #[test]
    fn test_storage_key_and_bookmarks_dir() {
        let key_a1 = BookmarkService::storage_key_for_path(Path::new("/tmp/a.bin"));
        let key_a2 = BookmarkService::storage_key_for_path(Path::new("/tmp/a.bin"));
        let key_b = BookmarkService::storage_key_for_path(Path::new("/tmp/b.bin"));
        assert_eq!(key_a1, key_a2);
        assert_ne!(key_a1, key_b);
        assert_eq!(key_a1.len(), 64);

        if let Some(dir) = BookmarkService::bookmarks_dir() {
            assert_eq!(dir.file_name().and_then(|n| n.to_str()), Some(BOOKMARKS_DIRECTORY));
            assert_eq!(
                dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
                Some(APPLICATION_CONFIG_DIRECTORY)
            );
        }
    }

    #[test]
    fn test_save_persisted_to_round_trip_and_empty_cleanup() {
        let dir = TempDirGuard::new("persist-roundtrip");
        let nested_bookmarks_dir = dir.0.join("nested_bookmarks");
        let doc_path = Path::new("/samples/firmware.bin");
        let storage_path = BookmarkService::storage_path_in(&nested_bookmarks_dir, doc_path);

        // Saving an empty slice when missing must not create the directory or file.
        BookmarkService::save_persisted_to(&storage_path, doc_path, &[]).expect("empty save");
        assert!(!nested_bookmarks_dir.exists());

        let items = vec![
            BookmarkItem::new(0x10, 4, BookmarkColor::Green, "ヘッダー\n2行目"),
            BookmarkItem::new(
                0x80,
                16,
                BookmarkColor::Custom {
                    r: 0x12,
                    g: 0x34,
                    b: 0x56,
                    a: 0x80,
                },
                "Custom RGBA",
            ),
        ];
        BookmarkService::save_persisted_to(&storage_path, doc_path, &items).expect("save persisted");
        assert!(storage_path.exists());

        let raw_yaml = fs::read_to_string(&storage_path).expect("read yaml");
        assert!(raw_yaml.contains("file_path: /samples/firmware.bin"));

        let loaded = BookmarkService::load_for_document_in(&nested_bookmarks_dir, doc_path);
        assert_eq!(loaded.len(), 2);
        assert_eq!((loaded[0].offset, loaded[0].size, loaded[0].color), (0x10, 4, BookmarkColor::Green));
        assert_eq!(loaded[0].comment, "ヘッダー\n2行目");
        assert_eq!(
            (loaded[1].offset, loaded[1].size, loaded[1].color),
            (
                0x80,
                16,
                BookmarkColor::Custom {
                    r: 0x12,
                    g: 0x34,
                    b: 0x56,
                    a: 0x80,
                }
            )
        );
        assert_eq!(loaded[1].comment, "Custom RGBA");

        // Saving an empty slice deletes the persisted file.
        BookmarkService::save_persisted_to(&storage_path, doc_path, &[]).expect("empty delete");
        assert!(!storage_path.exists());
    }

    #[test]
    fn test_save_persisted_to_failure_cleans_up_temp_file() {
        let dir = TempDirGuard::new("persist-fail");
        let target_dir = dir.0.join("dir_target");
        fs::create_dir_all(&target_dir).expect("create target dir");

        let items = vec![BookmarkItem::new(0, 4, BookmarkColor::Red, "Magic")];
        let err = BookmarkService::save_persisted_to(&target_dir, Path::new("/samples/a.bin"), &items).expect_err("must fail on directory");
        assert!(matches!(err, BookmarkServiceError::Io(_)));

        let entries: Vec<_> = fs::read_dir(&dir.0).expect("read dir").map(|e| e.expect("entry").file_name()).collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("dir_target")]);
    }

    #[test]
    fn test_load_corrupted_bookmarks_backs_up_and_returns_empty() {
        let dir = TempDirGuard::new("corrupted");
        let doc_path = Path::new("/samples/corrupt.bin");
        let storage_path = BookmarkService::storage_path_in(&dir.0, doc_path);
        fs::write(&storage_path, "bookmarks: [invalid\n").expect("write corrupted yaml");

        let coordinator = BookmarkSaveCoordinator::new();
        let loaded = BookmarkService::load_for_document_in_with_coordinator(&dir.0, doc_path, &coordinator);
        assert!(loaded.is_empty());

        let backup_path = storage_path.with_extension("yaml.bak");
        assert!(backup_path.exists());
        assert_eq!(fs::read_to_string(&backup_path).expect("read backup"), "bookmarks: [invalid\n");
    }

    #[test]
    fn test_coordinator_skips_superseded_and_exposes_pending_snapshot() {
        let dir = TempDirGuard::new("coord-generations");
        let coordinator = BookmarkSaveCoordinator::new();
        let doc_path = Path::new("/samples/gen.bin");
        let storage_path = BookmarkService::storage_path_in(&dir.0, doc_path);

        let gen1_items = vec![BookmarkItem::new(0, 4, BookmarkColor::Red, "First")];
        let gen2_items = vec![BookmarkItem::new(8, 8, BookmarkColor::Blue, "Second")];

        let gen1 = coordinator.enqueue(storage_path.clone(), doc_path.to_path_buf(), gen1_items);
        let gen2 = coordinator.enqueue(storage_path.clone(), doc_path.to_path_buf(), gen2_items.clone());

        // Pending snapshot returns the latest unflushed items before disk writes complete.
        let pending = BookmarkService::load_for_document_in_with_coordinator(&dir.0, doc_path, &coordinator);
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].comment, "Second");

        // Superseded generation skips writing.
        assert!(!coordinator.save_generation(&storage_path, gen1).expect("save gen1"));
        assert!(!storage_path.exists());

        // Latest generation persists and clears pending state.
        assert!(coordinator.save_generation(&storage_path, gen2).expect("save gen2"));
        assert!(storage_path.exists());
        assert!(coordinator.pending_snapshot(&storage_path).is_none());

        // Pending empty vec shadows the existing on-disk file until flushed.
        let gen3 = coordinator.enqueue(storage_path.clone(), doc_path.to_path_buf(), Vec::new());
        assert!(BookmarkService::load_for_document_in_with_coordinator(&dir.0, doc_path, &coordinator).is_empty());
        assert!(storage_path.exists());
        assert!(coordinator.save_generation(&storage_path, gen3).expect("save gen3"));
        assert!(!storage_path.exists());
    }

    #[test]
    fn test_coordinator_flush_all_pending() {
        let dir = TempDirGuard::new("coord-flush");
        let coordinator = BookmarkSaveCoordinator::new();

        // No-op when nothing is pending.
        assert!(coordinator.flush_all_pending().is_empty());
        assert_eq!(fs::read_dir(&dir.0).expect("read dir").count(), 0);

        let doc_a = Path::new("/samples/a.bin");
        let doc_b = Path::new("/samples/b.bin");
        let path_a = BookmarkService::storage_path_in(&dir.0, doc_a);
        let path_b = BookmarkService::storage_path_in(&dir.0, doc_b);

        coordinator.enqueue(path_a.clone(), doc_a.to_path_buf(), vec![BookmarkItem::new(0, 4, BookmarkColor::Yellow, "A")]);
        coordinator.enqueue(path_b.clone(), doc_b.to_path_buf(), vec![BookmarkItem::new(4, 4, BookmarkColor::Cyan, "B")]);

        assert!(coordinator.flush_all_pending().is_empty());
        assert!(path_a.exists());
        assert!(path_b.exists());
        assert!(coordinator.pending_snapshot(&path_a).is_none());
        assert!(coordinator.pending_snapshot(&path_b).is_none());
    }
}
