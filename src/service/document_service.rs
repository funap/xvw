use crate::core::address_map::AddressMap;
use crate::core::buffer::Buffer;
use crate::core::document::Document;
use crate::core::editor::Editor;
use crate::core::format::{FileFormat, HexFormatOptions};
use gpui_kit::{App, Entity, EntityId, Task, WeakEntity};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// Determines the target file format for saving, preferring file extensions if applicable.
pub fn determine_export_format(path: &Path, fallback_format: FileFormat) -> FileFormat {
    FileFormat::from_path(path).unwrap_or(fallback_format)
}

/// Serializes raw buffer bytes and address map into the bytes corresponding to the target format.
pub fn export_document_bytes(contents: &[u8], address_map: &AddressMap, format: FileFormat, format_options: &HexFormatOptions) -> Vec<u8> {
    format.encode_bytes(contents, address_map, format_options)
}

/// Typed format classification for documents opened or imported via [`DocumentService`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenedDocumentFormat {
    Binary,
    Base64,
    IntelHex,
    MotorolaSrec,
    MotorolaSrecS19,
    MotorolaSrecS28,
    MotorolaSrecS37,
    HexOrMot,
}

impl From<FileFormat> for OpenedDocumentFormat {
    fn from(value: FileFormat) -> Self {
        match value {
            FileFormat::Binary => Self::Binary,
            FileFormat::Base64 => Self::Base64,
            FileFormat::IntelHex => Self::IntelHex,
            FileFormat::MotorolaSrec => Self::MotorolaSrec,
            FileFormat::HexOrMot => Self::HexOrMot,
        }
    }
}

impl From<crate::core::format::HexFormat> for OpenedDocumentFormat {
    fn from(value: crate::core::format::HexFormat) -> Self {
        match value {
            crate::core::format::HexFormat::IntelHex => Self::IntelHex,
            crate::core::format::HexFormat::MotorolaS19 => Self::MotorolaSrecS19,
            crate::core::format::HexFormat::MotorolaS28 => Self::MotorolaSrecS28,
            crate::core::format::HexFormat::MotorolaS37 => Self::MotorolaSrecS37,
        }
    }
}

/// Typed errors returned by [`DocumentService`] operations.
#[derive(Debug)]
pub enum DocumentServiceError {
    Io(std::io::Error),
    IsDirectory { path: PathBuf },
    ReadOnly,
    Base64Parse(crate::core::format::Base64ImportError),
    HexImportParse(crate::core::format::HexImportError),
    TaskJoin(String),
}

impl std::fmt::Display for DocumentServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for DocumentServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Base64Parse(err) => Some(err),
            Self::HexImportParse(err) => Some(err),
            Self::IsDirectory { .. } | Self::ReadOnly | Self::TaskJoin(_) => None,
        }
    }
}

impl From<std::io::Error> for DocumentServiceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<tokio::task::JoinError> for DocumentServiceError {
    fn from(value: tokio::task::JoinError) -> Self {
        Self::TaskJoin(value.to_string())
    }
}

/// Result of opening or importing a document through DocumentService.
pub struct OpenedDocument {
    pub document: Arc<RwLock<Document>>,
    pub detected_format: FileFormat,
    pub format: OpenedDocumentFormat,
    pub address_gaps_count: usize,
}

trait EditorHandle {
    type Id: PartialEq + Copy;
    fn id(&self) -> Self::Id;
    fn is_alive(&self) -> bool;
}

impl EditorHandle for WeakEntity<Editor> {
    type Id = EntityId;

    fn id(&self) -> Self::Id {
        self.entity_id()
    }

    fn is_alive(&self) -> bool {
        self.upgrade().is_some()
    }
}

struct DocumentRegistry<E> {
    documents: HashMap<PathBuf, Arc<RwLock<Document>>>,
    editors: HashMap<PathBuf, Vec<E>>,
}

impl<E> Default for DocumentRegistry<E> {
    fn default() -> Self {
        Self {
            documents: HashMap::new(),
            editors: HashMap::new(),
        }
    }
}

impl<E: EditorHandle> DocumentRegistry<E> {
    fn is_known_key(&self, path: &Path) -> bool {
        self.editors.contains_key(path) || self.documents.contains_key(path)
    }

    /// Resolves the registry key (canonical path) for `path`.
    ///
    /// Registry keys are always canonical, so a path that already matches a
    /// registered key is returned as-is without touching the filesystem. Only
    /// unknown paths fall back to `canonicalize`.
    fn resolve_key_with(&self, path: &Path, canonicalize: impl FnOnce(&Path) -> PathBuf) -> PathBuf {
        if self.is_known_key(path) { path.to_path_buf() } else { canonicalize(path) }
    }

    fn register_editor(&mut self, path: PathBuf, editor: E) {
        let list = self.editors.entry(path).or_default();
        list.retain(|w| w.is_alive() && w.id() != editor.id());
        list.push(editor);
    }

    fn release_editor(&mut self, path: &Path, editor_id: E::Id) -> Option<Arc<RwLock<Document>>> {
        let remove_entry = if let Some(list) = self.editors.get_mut(path) {
            list.retain(|editor| editor.id() != editor_id && editor.is_alive());
            list.is_empty()
        } else {
            true
        };
        if remove_entry {
            self.editors.remove(path);
            self.documents.remove(path)
        } else {
            None
        }
    }

    fn retarget(&mut self, old_path: &Path, new_path: PathBuf) -> Option<Arc<RwLock<Document>>> {
        if old_path == new_path {
            return None;
        }
        let replaced = if let Some(doc) = self.documents.remove(old_path) {
            self.documents.insert(new_path.clone(), doc)
        } else {
            None
        };
        if let Some(moved) = self.editors.remove(old_path) {
            let dest = self.editors.entry(new_path.clone()).or_default();
            dest.retain(|editor| editor.is_alive());
            for editor in moved {
                if editor.is_alive() && !dest.iter().any(|existing| existing.id() == editor.id()) {
                    dest.push(editor);
                }
            }
            if dest.is_empty() {
                self.editors.remove(&new_path);
            }
        }
        replaced
    }
}

/// A service for managing file buffers, documents, and synchronization across open views.
/// It caches open files to avoid redundant reads and ensures thread-safe access.
#[derive(Clone)]
pub struct DocumentService {
    registry: Arc<RwLock<DocumentRegistry<WeakEntity<Editor>>>>,
}

impl std::fmt::Debug for DocumentService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentService").finish_non_exhaustive()
    }
}

impl DocumentService {
    /// Creates a new, empty DocumentService.
    pub fn new() -> Self {
        Self {
            registry: Arc::new(RwLock::new(DocumentRegistry::default())),
        }
    }

    /// Resolves the canonical registry key for `path`, skipping the `canonicalize`
    /// syscall when `path` is already a registered key (the common hot-path case).
    /// Only a miss (e.g. first registration of a path) touches the filesystem.
    fn resolve_key(&self, path: &Path) -> PathBuf {
        let registry = self.registry.read().expect("registry read lock");
        registry.resolve_key_with(path, |p| p.canonicalize().unwrap_or_else(|_| p.to_path_buf()))
    }

    /// Registers an editor weak entity for a given document path to receive live change notifications.
    pub fn register_editor(&self, path: PathBuf, editor: WeakEntity<Editor>) {
        let path = self.resolve_key(&path);
        self.registry.write().expect("registry write lock").register_editor(path, editor);
    }

    /// Releases one editor's ownership of a cached document.
    ///
    /// The cache remains available while another editor still references the
    /// same path. Once the last editor is released, the document cache entry
    /// is evicted atomically so a future open starts with a fresh document state.
    pub fn release_editor(&self, path: &Path, editor_id: EntityId) {
        let path = self.resolve_key(path);
        let evicted = self.registry.write().expect("registry write lock").release_editor(&path, editor_id);
        drop(evicted);
    }

    /// Updates the document cache key when a document is renamed / saved-as.
    pub fn retarget_document_cache(&self, old_path: &Path, new_path: PathBuf) {
        let old_path = self.resolve_key(old_path);
        let new_path = new_path.canonicalize().unwrap_or(new_path);
        let replaced = self.registry.write().expect("registry write lock").retarget(&old_path, new_path);
        drop(replaced);
    }

    /// Finalizes saving a document by verifying that history state has not changed,
    /// marking it as saved, and notifying observers.
    pub fn finalize_save_state(&self, document: &Arc<RwLock<Document>>, expected_state_id: usize, cx: &mut App) -> bool {
        let should_mark = document.read().map(|doc| doc.history().state_id() == expected_state_id).unwrap_or(false);
        if should_mark {
            if let Ok(mut doc_write) = document.write() {
                doc_write.mark_as_saved();
            }
            let path = document.read().map(|doc| doc.path().to_path_buf()).unwrap_or_default();
            self.notify_document_changed(&path, cx);
        }
        should_mark
    }

    /// Finalizes retargeting a document path (Save As), updating cache keys,
    /// updating document path, marking as saved if state matches, and notifying observers.
    pub fn finalize_save_as_state(&self, document: &Arc<RwLock<Document>>, new_path: PathBuf, expected_state_id: usize, cx: &mut App) {
        let old_path = document.read().map(|doc| doc.path().to_path_buf()).unwrap_or_default();

        if let Ok(mut doc_write) = document.write() {
            doc_write.set_path(new_path.clone());
            if doc_write.history().state_id() == expected_state_id {
                doc_write.mark_as_saved();
            }
        }

        self.retarget_document_cache(&old_path, new_path.clone());
        self.notify_document_changed(&new_path, cx);
    }

    /// Notifies all active editors viewing the document at `path` to invalidate layout and repaint.
    pub fn notify_document_changed(&self, path: &Path, cx: &mut App) {
        let path = self.resolve_key(path);
        let editors_to_notify: Vec<Entity<Editor>> = {
            let mut registry = self.registry.write().expect("registry write lock");
            if let Some(list) = registry.editors.get_mut(&path) {
                list.retain(|w| w.upgrade().is_some());
                list.iter().filter_map(|w| w.upgrade()).collect()
            } else {
                Vec::new()
            }
        };

        for editor in editors_to_notify {
            editor.update(cx, |ed, cx| {
                ed.invalidate_line_map();
                cx.notify();
            });
        }
    }

    /// Opens a file asynchronously.
    /// If the file is already in the cache, it returns the cached document.
    /// Otherwise, it reads the file from disk, adds it to the cache, and returns it.
    /// This operation is thread-safe.
    pub async fn open_file(&self, path: PathBuf) -> Result<Arc<RwLock<Document>>, DocumentServiceError> {
        let opened = self.open_or_import_file(path, None).await?;
        Ok(opened.document)
    }

    /// Opens or imports a file asynchronously according to optional format instructions.
    /// Caches the resulting document in `documents`.
    pub async fn open_or_import_file(&self, path: PathBuf, format_hint: Option<FileFormat>) -> Result<OpenedDocument, DocumentServiceError> {
        let path = path.canonicalize().unwrap_or(path);

        let cached = self.registry.read().expect("registry read lock").documents.get(&path).cloned();
        if let Some(document) = cached {
            let opened = opened_document_from_cached(&document);
            if cached_format_matches_hint(opened.detected_format, format_hint) {
                return Ok(opened);
            }
        }

        let is_import = format_hint.map(|f| f.is_import()).unwrap_or(false);
        let path_clone = path.clone();

        let (doc, detected_format, format, address_gaps_count) = if is_import {
            tokio::task::spawn_blocking(move || -> Result<(Document, FileFormat, OpenedDocumentFormat, usize), DocumentServiceError> {
                if std::fs::metadata(&path_clone)?.is_dir() {
                    return Err(DocumentServiceError::IsDirectory { path: path_clone });
                }
                let content = std::fs::read_to_string(&path_clone)?;
                if format_hint == Some(FileFormat::Base64) {
                    let data = crate::core::format::parse_base64(&content).map_err(DocumentServiceError::Base64Parse)?;
                    let buffer = Buffer::new(data);
                    let doc = Document::new_read_only(path_clone, buffer).with_format(FileFormat::Base64);
                    Ok((doc, FileFormat::Base64, OpenedDocumentFormat::Base64, 0))
                } else {
                    let parse_result = match format_hint {
                        Some(FileFormat::IntelHex) => crate::core::format::parse_intel_hex(&content),
                        Some(FileFormat::MotorolaSrec) => crate::core::format::parse_motorola_srec(&content),
                        _ => crate::core::format::parse_hex_or_mot(&content),
                    }
                    .map_err(DocumentServiceError::HexImportParse)?;

                    let file_format = FileFormat::from(parse_result.format);
                    let opened_format = OpenedDocumentFormat::from(parse_result.format);
                    let gaps = if parse_result.address_map.has_gaps() {
                        parse_result.address_map.segments.len()
                    } else {
                        0
                    };
                    let buffer = Buffer::new(parse_result.data);
                    let doc = Document::new_read_only(path_clone, buffer)
                        .with_address_map(parse_result.address_map)
                        .with_format_options(parse_result.format_options)
                        .with_format(file_format);
                    Ok((doc, file_format, opened_format, gaps))
                }
            })
            .await??
        } else {
            tokio::task::spawn_blocking(move || -> Result<(Document, FileFormat, OpenedDocumentFormat, usize), DocumentServiceError> {
                if std::fs::metadata(&path_clone)?.is_dir() {
                    return Err(DocumentServiceError::IsDirectory { path: path_clone });
                }
                let file = std::fs::File::open(&path_clone)?;
                let metadata = file.metadata()?;
                if metadata.is_dir() {
                    return Err(DocumentServiceError::IsDirectory { path: path_clone });
                }
                let buffer = if metadata.len() == 0 {
                    Buffer::empty()
                } else {
                    // SAFETY: Memory mapping the opened file is safe as long as the file is not
                    // concurrently truncated or modified outside this process. Buffer encapsulates
                    // read-only access to this memory mapping.
                    let mmap = unsafe { memmap2::MmapOptions::new().map(&file)? };
                    Buffer::from_mmap(mmap)
                };
                let mut doc = Document::new_read_only(path_clone, buffer);
                doc.format = FileFormat::Binary;
                Ok((doc, FileFormat::Binary, OpenedDocumentFormat::Binary, 0))
            })
            .await??
        };

        let new_document = Arc::new(RwLock::new(doc));
        let opened = OpenedDocument {
            document: new_document,
            detected_format,
            format,
            address_gaps_count,
        };
        Ok(self.insert_or_reuse_cached(path, format_hint, opened))
    }

    fn insert_or_reuse_cached(&self, path: PathBuf, format_hint: Option<FileFormat>, opened: OpenedDocument) -> OpenedDocument {
        let mut registry = self.registry.write().expect("registry write lock");
        if let Some(existing) = registry.documents.get(&path) {
            let existing_opened = opened_document_from_cached(existing);
            if cached_format_matches_hint(existing_opened.detected_format, format_hint) {
                drop(registry);
                drop(opened);
                return existing_opened;
            }
        }

        let replaced = registry.documents.insert(path, opened.document.clone());
        drop(registry);
        drop(replaced);
        opened
    }

    /// Closes a file by removing it from the document cache.
    #[allow(dead_code)]
    pub fn close_file(&self, path: &std::path::Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let removed = self.registry.write().expect("registry write lock").documents.remove(&path);
        drop(removed);
    }

    /// Writes the current document snapshot to its path on a background
    /// executor. The document lock is released before any filesystem await.
    pub fn save_document(&self, document: Arc<RwLock<Document>>, cx: &App) -> Task<Result<(), DocumentServiceError>> {
        let (path, buffer, address_map, format, format_options) = {
            let document = document.read().expect("document read lock");
            if document.is_read_only() {
                return cx.background_executor().spawn(async { Err(DocumentServiceError::ReadOnly) });
            }
            (
                document.path().to_path_buf(),
                document.buffer().clone(),
                document.address_map.clone(),
                document.format,
                document.format_options.clone(),
            )
        };
        cx.background_executor().spawn(async move {
            let bytes_to_write = export_document_bytes(buffer.data(), &address_map, format, &format_options);
            drop(buffer);
            write_document_bytes(&path, &bytes_to_write)
        })
    }

    /// Writes a document snapshot to an explicit path on a background
    /// executor. This is used by Save As workflows.
    pub fn save_document_to_path(&self, document: Arc<RwLock<Document>>, path: PathBuf, cx: &App) -> Task<Result<(), DocumentServiceError>> {
        let (buffer, address_map, format, format_options) = {
            let document = document.read().expect("document read lock");
            let target_format = determine_export_format(&path, document.format);
            (
                document.buffer().clone(),
                document.address_map.clone(),
                target_format,
                document.format_options.clone(),
            )
        };
        cx.background_executor().spawn(async move {
            let bytes_to_write = export_document_bytes(buffer.data(), &address_map, format, &format_options);
            drop(buffer);
            write_document_bytes(&path, &bytes_to_write)
        })
    }

    /// Exports raw bytes with custom formatting function to target path on background executor.
    pub fn export_document_to_path(
        &self,
        document: Arc<RwLock<Document>>,
        path: PathBuf,
        export_fn: fn(&[u8], &AddressMap, &HexFormatOptions) -> Vec<u8>,
        cx: &App,
    ) -> Task<Result<(), DocumentServiceError>> {
        let snapshot = ExportSnapshot::capture(&document);
        cx.background_executor()
            .spawn(async move { execute_export_snapshot(snapshot, &path, export_fn) })
    }
}

struct ExportSnapshot {
    buffer: Buffer,
    address_map: AddressMap,
    format_options: HexFormatOptions,
}

impl ExportSnapshot {
    fn capture(document: &Arc<RwLock<Document>>) -> Self {
        let doc = document.read().expect("document read lock");
        Self {
            buffer: doc.buffer().clone(),
            address_map: doc.address_map.clone(),
            format_options: doc.format_options.clone(),
        }
    }
}

fn execute_export_snapshot(
    snapshot: ExportSnapshot,
    path: &Path,
    export_fn: fn(&[u8], &AddressMap, &HexFormatOptions) -> Vec<u8>,
) -> Result<(), DocumentServiceError> {
    let bytes = export_fn(snapshot.buffer.data(), &snapshot.address_map, &snapshot.format_options);
    drop(snapshot.buffer);
    write_document_bytes(path, &bytes)
}

fn cached_format_matches_hint(cached_format: FileFormat, format_hint: Option<FileFormat>) -> bool {
    match format_hint {
        None | Some(FileFormat::Binary) => cached_format == FileFormat::Binary,
        Some(FileFormat::HexOrMot) => matches!(cached_format, FileFormat::IntelHex | FileFormat::MotorolaSrec),
        Some(expected) => cached_format == expected,
    }
}

fn opened_document_from_cached(document: &Arc<RwLock<Document>>) -> OpenedDocument {
    let doc_read = document.read().expect("document read lock");
    let detected_format = doc_read.format;
    let format = OpenedDocumentFormat::from(detected_format);
    let address_gaps_count = if doc_read.address_map.has_gaps() {
        doc_read.address_map.segments.len()
    } else {
        0
    };
    OpenedDocument {
        document: document.clone(),
        detected_format,
        format,
        address_gaps_count,
    }
}

static ATOMIC_WRITE_NONCE: AtomicU64 = AtomicU64::new(0);

/// Writes serialized document bytes atomically to `path` via a same-directory
/// temporary file and rename.
///
/// Replacing the directory entry instead of truncating in place prevents
/// partial-write corruption and avoids mutating or truncating live memory-mapped
/// `Buffer` snapshots pointing at the previous inode.
pub(crate) fn write_document_bytes(path: &Path, bytes: &[u8]) -> Result<(), DocumentServiceError> {
    let Some(raw_file_name) = path.file_name() else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "target path has no file name").into());
    };

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let existing_permissions = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.permissions());

    let file_name = raw_file_name.to_string_lossy();
    let nonce = ATOMIC_WRITE_NONCE.fetch_add(1, Ordering::Relaxed);
    let temp_name = format!(".{file_name}.xvw-tmp.{}.{nonce}", std::process::id());
    let temp_path = path.with_file_name(temp_name);

    let write_result = (|| -> std::io::Result<()> {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Some(perms) = existing_permissions {
            // Best-effort permission preservation; ignore failures on filesystems that disallow chmod.
            let _ = file.set_permissions(perms);
        }
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(DocumentServiceError::Io(err));
    }

    if let Err(err) = std::fs::rename(&temp_path, path) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(DocumentServiceError::Io(err));
    }

    Ok(())
}

impl Default for DocumentService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestFile(PathBuf);

    impl TestFile {
        fn create(label: &str, contents: &[u8]) -> Self {
            let path = temporary_path(label);
            std::fs::write(&path, contents).expect("write test file");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn temporary_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must be after the Unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("xvw-document-service-{label}-{}-{nonce}.bin", std::process::id()))
    }

    #[test]
    fn test_document_service_register_empty() {
        let service = DocumentService::new();
        let path = PathBuf::from("test_doc.bin");
        assert!(!service.registry.read().unwrap().editors.contains_key(&path));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_file_caches_and_reopens_documents() {
        let file = TestFile::create("cache", &[0x10, 0x20, 0x30]);

        let service = DocumentService::new();
        let first = service.open_file(file.path().to_path_buf()).await.expect("open test file");
        assert_eq!(first.read().unwrap().buffer().data(), &[0x10, 0x20, 0x30]);
        assert!(first.read().unwrap().is_read_only());

        let second = service.open_file(file.path().to_path_buf()).await.expect("open cached file");
        assert!(Arc::ptr_eq(&first, &second), "opening a cached path must reuse its document");

        service.close_file(file.path());
        let reopened = service.open_file(file.path().to_path_buf()).await.expect("reopen test file");
        assert!(!Arc::ptr_eq(&first, &reopened), "closing a file must evict its cached document");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_file_returns_an_error_for_missing_path() {
        let path = temporary_path("missing");
        let service = DocumentService::new();

        let result = service.open_file(path).await;

        assert!(result.is_err());
    }

    #[test]
    fn test_save_document_with_address_map_to_bin_and_mot() {
        let data = vec![0x11, 0x22, 0x33, 0x44];
        let map = crate::core::address_map::AddressMap::from_segments(vec![
            crate::core::address_map::MemorySegment {
                buffer_offset: 0,
                address: 4,
                length: 2,
            },
            crate::core::address_map::MemorySegment {
                buffer_offset: 2,
                address: 8,
                length: 2,
            },
        ]);

        let doc = Document::new(PathBuf::from("test.mot"), crate::core::buffer::Buffer::new(data)).with_address_map(map);

        let bin_path = PathBuf::from("output.bin");
        let mot_path = PathBuf::from("output.mot");

        assert!(!crate::core::format::is_mot_extension(&bin_path));
        assert!(crate::core::format::is_mot_extension(&mot_path));

        let bin_bytes = crate::core::format::export_raw_binary(doc.buffer().data(), &doc.address_map, 0x00);
        assert_eq!(bin_bytes.len(), 10);
        assert_eq!(bin_bytes, vec![0, 0, 0, 0, 0x11, 0x22, 0, 0, 0x33, 0x44]);

        let mot_string = crate::core::format::export_motorola_srec(doc.buffer().data(), &doc.address_map, &doc.format_options);
        assert!(mot_string.contains("S1") || mot_string.contains("S2") || mot_string.contains("S3"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_file_opens_hex_as_raw_binary_without_auto_detection() {
        let hex_content = ":0400000001020304F2\n:00000001FF\n";
        let file = TestFile::create("sample.hex", hex_content.as_bytes());

        let service = DocumentService::new();
        let doc_arc = service.open_file(file.path().to_path_buf()).await.expect("open hex file");
        let doc = doc_arc.read().unwrap();

        // The buffer must contain the literal raw ASCII bytes of the file, not decoded segments.
        assert_eq!(doc.buffer().data(), hex_content.as_bytes());
        assert_eq!(doc.address_map, crate::core::address_map::AddressMap::default());
        assert_eq!(doc.format, crate::core::format::FileFormat::Binary);
    }

    #[test]
    fn test_export_document_as_base64() {
        let data = vec![0x48, 0x65, 0x6C, 0x6C, 0x6F]; // "Hello"
        let map = crate::core::address_map::AddressMap::default();
        let doc = Document::new(PathBuf::from("test.b64"), crate::core::buffer::Buffer::new(data)).with_format(crate::core::format::FileFormat::Base64);

        let b64_path = PathBuf::from("output.b64");
        assert!(crate::core::format::is_base64_extension(&b64_path));

        let b64_string = crate::core::format::export_base64(doc.buffer().data(), &map, &doc.format_options);
        assert_eq!(b64_string.trim(), "SGVsbG8=");
        let parsed = crate::core::format::parse_base64(&b64_string).expect("parse exported base64");
        assert_eq!(parsed, b"Hello");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_file_opens_empty_file_successfully() {
        let file = TestFile::create("empty", &[]);
        let service = DocumentService::new();
        let doc_arc = service.open_file(file.path().to_path_buf()).await.expect("open empty file");
        let doc = doc_arc.read().unwrap();
        assert!(doc.buffer().is_empty());
        assert_eq!(doc.buffer().len(), 0);
    }

    #[test]
    fn test_determine_export_format_extension_detection() {
        assert_eq!(determine_export_format(Path::new("file.mot"), FileFormat::Binary), FileFormat::MotorolaSrec);
        assert_eq!(determine_export_format(Path::new("file.hex"), FileFormat::Binary), FileFormat::IntelHex);
        assert_eq!(determine_export_format(Path::new("file.b64"), FileFormat::Binary), FileFormat::Base64);
        assert_eq!(determine_export_format(Path::new("file.bin"), FileFormat::Binary), FileFormat::Binary);
    }

    #[test]
    fn test_export_document_bytes_binary_and_base64() {
        let contents = b"Test binary data";
        let map = AddressMap::default();

        let opts = HexFormatOptions::default();
        let raw = export_document_bytes(contents, &map, FileFormat::Binary, &opts);
        assert_eq!(raw, contents);

        let b64 = export_document_bytes(contents, &map, FileFormat::Base64, &opts);
        let b64_str = String::from_utf8(b64).expect("valid utf-8 base64");
        let decoded = crate::core::format::parse_base64(&b64_str).expect("decode base64");
        assert_eq!(decoded, contents);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_or_import_file_caches_imported_hex() {
        let hex_content = ":020000040000FA\n:0400000001020304F2\n:00000001FF\n";
        let file = TestFile::create("import_cache.hex", hex_content.as_bytes());

        let service = DocumentService::new();
        let opened = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::IntelHex))
            .await
            .expect("import hex file");

        assert_eq!(opened.detected_format, FileFormat::IntelHex);
        assert_eq!(opened.document.read().unwrap().buffer().data(), &[1, 2, 3, 4]);

        let second = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::IntelHex))
            .await
            .expect("re-open imported hex file");
        assert!(Arc::ptr_eq(&opened.document, &second.document));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_or_import_file_auto_detects_srec_with_hex_or_mot_hint() {
        let srec_content = "S0030000FC\nS107100001020304DE\nS9030000FC\n";
        let file = TestFile::create("import_auto.mot", srec_content.as_bytes());

        let service = DocumentService::new();
        let opened = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::HexOrMot))
            .await
            .expect("import srec file");

        assert_eq!(opened.detected_format, FileFormat::MotorolaSrec);
        assert_eq!(opened.document.read().unwrap().buffer().data(), &[1, 2, 3, 4]);
    }

    #[test]
    fn test_retarget_document_cache_updates_keys() {
        let service = DocumentService::new();
        let old_path = PathBuf::from("/tmp/xvw_test_old.bin");
        let new_path = PathBuf::from("/tmp/xvw_test_new.bin");
        let doc = Arc::new(RwLock::new(Document::new(old_path.clone(), Buffer::new(vec![1, 2, 3]))));

        service.registry.write().unwrap().documents.insert(old_path.clone(), doc.clone());
        assert!(service.registry.read().unwrap().documents.contains_key(&old_path));

        service.retarget_document_cache(&old_path, new_path.clone());
        assert!(!service.registry.read().unwrap().documents.contains_key(&old_path));
        assert!(service.registry.read().unwrap().documents.contains_key(&new_path));
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock must be after the Unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("xvw-document-service-dir-{label}-{}-{nonce}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn write_document_bytes_preserves_live_mmap_snapshot() {
        let dir = TempDirGuard::new("atomic-mmap");
        let target = dir.0.join("sample.bin");
        let original = vec![0xAA; 8192];
        let updated = vec![0xBB; 8192];
        std::fs::write(&target, &original).expect("seed file");

        let service = DocumentService::new();
        let doc = service.open_file(target.clone()).await.expect("open mmap document");
        let mmap_snapshot = doc.read().unwrap().buffer().clone();
        assert_eq!(mmap_snapshot.data(), original.as_slice());

        write_document_bytes(&target, &updated).expect("write updated document");

        // Atomic replacement creates a new inode instead of overwriting in place,
        // so any existing memory-mapped Buffer snapshot keeps its original bytes.
        assert_eq!(mmap_snapshot.data(), original.as_slice());
        assert_eq!(std::fs::read(&target).expect("read updated file"), updated);

        // Replacing with a much shorter file must also remain safe for the live mmap snapshot.
        let shorter = vec![0xCC; 16];
        write_document_bytes(&target, &shorter).expect("write shorter document");
        assert_eq!(mmap_snapshot.data(), original.as_slice());
        assert_eq!(std::fs::read(&target).expect("read shorter file"), shorter);

        let entries: Vec<_> = std::fs::read_dir(&dir.0)
            .expect("read temp dir")
            .map(|e| e.expect("dir entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("sample.bin")]);
    }

    #[test]
    fn write_document_bytes_creates_missing_parent_directories() {
        let dir = TempDirGuard::new("atomic-nested");
        let target = dir.0.join("nested").join("dir").join("out.bin");

        write_document_bytes(&target, b"hello").expect("write nested file");
        assert_eq!(std::fs::read(&target).expect("read nested file"), b"hello");
    }

    #[test]
    fn write_document_bytes_failure_cleans_up_temp_files() {
        let dir = TempDirGuard::new("atomic-fail");
        let existing_dir = dir.0.join("cannot_overwrite_dir");
        std::fs::create_dir(&existing_dir).expect("create subdirectory");

        let err = write_document_bytes(&existing_dir, b"payload").expect_err("writing onto a directory must fail");
        assert!(matches!(err, DocumentServiceError::Io(_)));

        let entries: Vec<_> = std::fs::read_dir(&dir.0)
            .expect("read temp dir")
            .map(|e| e.expect("dir entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("cannot_overwrite_dir")]);
    }

    #[cfg(unix)]
    #[test]
    fn write_document_bytes_preserves_existing_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDirGuard::new("atomic-perms");
        let target = dir.0.join("executable.bin");
        std::fs::write(&target, b"old").expect("seed file");
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o750)).expect("set permissions");

        write_document_bytes(&target, b"new-content").expect("write updated file");

        let mode = std::fs::metadata(&target).expect("stat file").permissions().mode() & 0o777;
        assert_eq!(mode, 0o750);
        assert_eq!(std::fs::read(&target).expect("read file"), b"new-content");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_or_import_file_respects_format_hint_on_cached_path() {
        let hex_content = ":0400000001020304F2\n:00000001FF\n";
        let file = TestFile::create("format_switch.hex", hex_content.as_bytes());
        let service = DocumentService::new();

        // 1. Open as raw binary first.
        let raw_doc = service.open_file(file.path().to_path_buf()).await.expect("open raw binary");
        assert_eq!(raw_doc.read().unwrap().format, FileFormat::Binary);
        assert_eq!(raw_doc.read().unwrap().buffer().data(), hex_content.as_bytes());

        // 2. Import the same path as Intel HEX: must not reuse the cached Binary document.
        let imported = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::IntelHex))
            .await
            .expect("import as intel hex");
        assert_eq!(imported.detected_format, FileFormat::IntelHex);
        assert_eq!(imported.format, OpenedDocumentFormat::IntelHex);
        assert_eq!(imported.document.read().unwrap().buffer().data(), &[1, 2, 3, 4]);
        assert!(!Arc::ptr_eq(&raw_doc, &imported.document));

        // 3. Auto-detect HexOrMot is compatible with cached IntelHex and reuses the same Arc.
        let reused = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::HexOrMot))
            .await
            .expect("reuse intel hex via HexOrMot");
        assert_eq!(reused.detected_format, FileFormat::IntelHex);
        assert!(Arc::ptr_eq(&imported.document, &reused.document));

        // 4. Re-opening as raw binary (None) must not reuse the cached IntelHex document.
        let raw_again = service.open_file(file.path().to_path_buf()).await.expect("reopen raw binary");
        assert_eq!(raw_again.read().unwrap().format, FileFormat::Binary);
        assert_eq!(raw_again.read().unwrap().buffer().data(), hex_content.as_bytes());
        assert!(!Arc::ptr_eq(&imported.document, &raw_again));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_or_import_file_distinguishes_base64_and_binary_cache_entries() {
        let b64_content = b"SGVsbG8=";
        let file = TestFile::create("sample.b64", b64_content);
        let service = DocumentService::new();

        let imported = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::Base64))
            .await
            .expect("import base64");
        assert_eq!(imported.detected_format, FileFormat::Base64);
        assert_eq!(imported.document.read().unwrap().buffer().data(), b"Hello");

        let raw = service
            .open_or_import_file(file.path().to_path_buf(), Some(FileFormat::Binary))
            .await
            .expect("open base64 file as binary");
        assert_eq!(raw.detected_format, FileFormat::Binary);
        assert_eq!(raw.document.read().unwrap().buffer().data(), b64_content);
        assert!(!Arc::ptr_eq(&imported.document, &raw.document));
    }

    #[test]
    fn insert_or_reuse_cached_uses_existing_metadata_on_compatible_collision_and_replaces_on_mismatch() {
        let service = DocumentService::new();
        let path = PathBuf::from("/tmp/xvw_concurrent_collision.hex");

        let gapped_map = AddressMap::from_segments(vec![
            crate::core::address_map::MemorySegment {
                buffer_offset: 0,
                address: 0x1000,
                length: 2,
            },
            crate::core::address_map::MemorySegment {
                buffer_offset: 2,
                address: 0x2000,
                length: 2,
            },
        ]);
        let existing_doc = Arc::new(RwLock::new(
            Document::new_read_only(path.clone(), Buffer::new(vec![1, 2, 3, 4]))
                .with_address_map(gapped_map)
                .with_format(FileFormat::IntelHex),
        ));
        service.registry.write().unwrap().documents.insert(path.clone(), existing_doc.clone());

        // Compatible concurrent insert (HexOrMot matches cached IntelHex):
        // must return `existing_doc` paired with `existing_doc`'s metadata, not the discarded candidate's metadata.
        let candidate_same = OpenedDocument {
            document: Arc::new(RwLock::new(
                Document::new_read_only(path.clone(), Buffer::new(vec![9, 9])).with_format(FileFormat::MotorolaSrec),
            )),
            detected_format: FileFormat::MotorolaSrec,
            format: OpenedDocumentFormat::MotorolaSrecS19,
            address_gaps_count: 0,
        };
        let resolved = service.insert_or_reuse_cached(path.clone(), Some(FileFormat::HexOrMot), candidate_same);
        assert!(Arc::ptr_eq(&resolved.document, &existing_doc));
        assert_eq!(resolved.detected_format, FileFormat::IntelHex);
        assert_eq!(resolved.format, OpenedDocumentFormat::IntelHex);
        assert_eq!(resolved.address_gaps_count, 2);

        // Incompatible concurrent insert (Binary requested while IntelHex is cached):
        // must replace cache with the newly loaded Binary document instead of returning IntelHex.
        let binary_doc = Arc::new(RwLock::new(
            Document::new_read_only(path.clone(), Buffer::new(b":00000001FF".to_vec())).with_format(FileFormat::Binary),
        ));
        let candidate_binary = OpenedDocument {
            document: binary_doc.clone(),
            detected_format: FileFormat::Binary,
            format: OpenedDocumentFormat::Binary,
            address_gaps_count: 0,
        };
        let replaced = service.insert_or_reuse_cached(path.clone(), None, candidate_binary);
        assert!(Arc::ptr_eq(&replaced.document, &binary_doc));
        assert_eq!(replaced.detected_format, FileFormat::Binary);
        assert!(Arc::ptr_eq(service.registry.read().unwrap().documents.get(&path).unwrap(), &binary_doc));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn export_snapshot_shares_underlying_buffer_without_copying() {
        let dir = TempDirGuard::new("export-zero-copy");
        let source_path = dir.0.join("source.bin");
        let export_path = dir.0.join("exported.b64");
        let payload = vec![0x48, 0x65, 0x6C, 0x6C, 0x6F, 0x21];
        std::fs::write(&source_path, &payload).expect("write source file");

        // 1. Memory-mapped document opened via DocumentService.
        let service = DocumentService::new();
        let mmap_doc = service.open_file(source_path.clone()).await.expect("open mmap file");
        let mmap_snapshot = ExportSnapshot::capture(&mmap_doc);
        assert!(
            std::ptr::eq(mmap_snapshot.buffer.data().as_ptr(), mmap_doc.read().unwrap().buffer().data().as_ptr()),
            "export snapshot must share the underlying mmap buffer without copying on the UI thread"
        );

        // 2. In-memory document with subsequent mutation verifying COW isolation.
        let mem_doc = Arc::new(RwLock::new(Document::new(source_path, Buffer::new(payload.clone()))));
        let mem_snapshot = ExportSnapshot::capture(&mem_doc);
        assert!(
            std::ptr::eq(mem_snapshot.buffer.data().as_ptr(), mem_doc.read().unwrap().buffer().data().as_ptr()),
            "export snapshot must share the underlying Arc<Vec<u8>> without copying on the UI thread"
        );

        // Mutating the document after capture triggers copy-on-write without altering the snapshot.
        assert!(mem_doc.write().unwrap().replace_bytes(0, 1, &[0xFF]));
        assert_eq!(mem_snapshot.buffer.data(), payload.as_slice());

        // Export writes the captured snapshot bytes atomically.
        execute_export_snapshot(mem_snapshot, &export_path, |data, map, opts| {
            crate::core::format::export_base64(data, map, opts).into_bytes()
        })
        .expect("execute export snapshot");
        let exported = std::fs::read_to_string(&export_path).expect("read exported file");
        let decoded = crate::core::format::parse_base64(&exported).expect("decode exported base64");
        assert_eq!(decoded, payload);
    }

    #[derive(Clone)]
    struct FakeEditor {
        id: u64,
        alive: Arc<std::sync::atomic::AtomicBool>,
    }

    impl FakeEditor {
        fn live(id: u64) -> Self {
            Self {
                id,
                alive: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            }
        }
    }

    impl EditorHandle for FakeEditor {
        type Id = u64;

        fn id(&self) -> Self::Id {
            self.id
        }

        fn is_alive(&self) -> bool {
            self.alive.load(Ordering::Acquire)
        }
    }

    #[test]
    fn test_registry_retarget_merges_existing_editors_at_destination() {
        let mut registry = DocumentRegistry::<FakeEditor>::default();
        let old_path = PathBuf::from("/tmp/xvw_retarget_old.bin");
        let new_path = PathBuf::from("/tmp/xvw_retarget_new.bin");

        let old_doc = Arc::new(RwLock::new(Document::new(old_path.clone(), Buffer::new(vec![1, 2]))));
        let new_doc = Arc::new(RwLock::new(Document::new(new_path.clone(), Buffer::new(vec![3, 4]))));
        registry.documents.insert(old_path.clone(), old_doc.clone());
        registry.documents.insert(new_path.clone(), new_doc.clone());

        let old_editor = FakeEditor::live(1);
        let existing_dest_editor = FakeEditor::live(2);
        let dead_dest_editor = FakeEditor::live(3);
        dead_dest_editor.alive.store(false, Ordering::Release);

        registry.register_editor(old_path.clone(), old_editor);
        registry.register_editor(new_path.clone(), existing_dest_editor);
        registry.editors.get_mut(&new_path).unwrap().push(dead_dest_editor);

        let replaced = registry.retarget(&old_path, new_path.clone());
        assert!(replaced.as_ref().is_some_and(|d| Arc::ptr_eq(d, &new_doc)));
        assert!(!registry.documents.contains_key(&old_path));
        assert!(Arc::ptr_eq(registry.documents.get(&new_path).unwrap(), &old_doc));
        assert!(!registry.editors.contains_key(&old_path));

        let dest_ids: Vec<u64> = registry.editors.get(&new_path).expect("dest editors").iter().map(|e| e.id()).collect();
        assert!(
            dest_ids.contains(&1) && dest_ids.contains(&2),
            "retarget must preserve existing live editors at destination while moving source editors; got {dest_ids:?}"
        );
        assert!(!dest_ids.contains(&3), "retarget must prune dead editors at destination");
    }

    #[test]
    fn test_registry_release_editor_evicts_only_after_last_live_editor() {
        let mut registry = DocumentRegistry::<FakeEditor>::default();
        let path = PathBuf::from("/tmp/xvw_release_evict.bin");
        let doc = Arc::new(RwLock::new(Document::new(path.clone(), Buffer::new(vec![0xAA]))));
        registry.documents.insert(path.clone(), doc.clone());

        let e1 = FakeEditor::live(10);
        let e2 = FakeEditor::live(20);
        registry.register_editor(path.clone(), e1);
        registry.register_editor(path.clone(), e2.clone());

        // Releasing first editor keeps the cached document alive for the remaining editor.
        assert!(registry.release_editor(&path, 10).is_none());
        assert!(registry.documents.contains_key(&path));

        // Releasing the last live editor evicts both editors and document atomically.
        let evicted = registry.release_editor(&path, 20);
        assert!(evicted.as_ref().is_some_and(|d| Arc::ptr_eq(d, &doc)));
        assert!(!registry.documents.contains_key(&path));
        assert!(!registry.editors.contains_key(&path));
    }

    #[test]
    fn test_registry_resolve_key_skips_canonicalize_for_registered_path() {
        let mut registry = DocumentRegistry::<FakeEditor>::default();
        let key = PathBuf::from("/tmp/xvw_resolve_hit.bin");
        registry.register_editor(key.clone(), FakeEditor::live(1));

        let calls = std::cell::Cell::new(0usize);
        let resolved = registry.resolve_key_with(&key, |p| {
            calls.set(calls.get() + 1);
            p.to_path_buf()
        });
        assert_eq!(resolved, key);
        assert_eq!(
            calls.get(),
            0,
            "registered keys are already canonical; the hot path must not hit the filesystem"
        );
    }

    #[test]
    fn test_registry_resolve_key_canonicalizes_on_miss() {
        let registry = DocumentRegistry::<FakeEditor>::default();
        let calls = std::cell::Cell::new(0usize);
        let canonical = PathBuf::from("/tmp/xvw_resolve_canonical.bin");
        let resolved = registry.resolve_key_with(Path::new("/tmp/./xvw_resolve_alias.bin"), |_| {
            calls.set(calls.get() + 1);
            canonical.clone()
        });
        assert_eq!(resolved, canonical);
        assert_eq!(calls.get(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn open_or_import_file_rejects_directory_path_with_is_directory_error() {
        let dir = TempDirGuard::new("open-dir");
        let service = DocumentService::new();

        let binary_err = service.open_file(dir.0.clone()).await.err().expect("opening a directory as binary must fail");
        assert!(
            matches!(binary_err, DocumentServiceError::IsDirectory { .. }),
            "expected IsDirectory error for binary open, got {binary_err:?}"
        );

        let import_err = service
            .open_or_import_file(dir.0.clone(), Some(FileFormat::IntelHex))
            .await
            .err()
            .expect("importing a directory must fail");
        assert!(
            matches!(import_err, DocumentServiceError::IsDirectory { .. }),
            "expected IsDirectory error for import open, got {import_err:?}"
        );
    }
}
