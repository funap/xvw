use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use gpui_kit::{App, Task};

use crate::core::address_map::AddressMap;
use crate::core::buffer::Buffer;
use crate::core::checksum::{crc32, sha256};
use crate::core::diff::{DiffResult, compute_simple_diff};
use crate::core::diff_export::{DiffHtmlExportConfig, DiffHtmlExportSummary, DiffHtmlSideInput, write_diff_html};
use crate::core::document::Document;

/// Typed errors returned by [`DiffService`] and headless diff export helpers.
#[derive(Debug)]
pub enum DiffServiceError {
    OpenFile { path: PathBuf, source: std::io::Error },
    ReadMetadata { path: PathBuf, source: std::io::Error },
    IsDirectory { path: PathBuf },
    MemoryMap { path: PathBuf, source: std::io::Error },
    CreateOutputDir { path: PathBuf, source: std::io::Error },
    CreateOutputFile { path: PathBuf, source: std::io::Error },
    WriteReport { path: PathBuf, source: std::io::Error },
    FlushReport { path: PathBuf, source: std::io::Error },
}

impl std::fmt::Display for DiffServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for DiffServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::OpenFile { source, .. }
            | Self::ReadMetadata { source, .. }
            | Self::MemoryMap { source, .. }
            | Self::CreateOutputDir { source, .. }
            | Self::CreateOutputFile { source, .. }
            | Self::WriteReport { source, .. }
            | Self::FlushReport { source, .. } => Some(source),
            Self::IsDirectory { .. } => None,
        }
    }
}

/// Snapshot of one compared document side for off-thread HTML diff export.
#[derive(Clone)]
pub struct DiffExportSideSnapshot {
    pub path: PathBuf,
    pub fallback_name: Option<String>,
    pub buffer: Buffer,
    pub address_map: AddressMap,
    pub is_dirty: bool,
    pub is_read_only: bool,
}

/// Complete request passed to background or headless diff HTML export.
pub struct DiffExportRequest {
    pub left: DiffExportSideSnapshot,
    pub right: DiffExportSideSnapshot,
    pub diff_result: Option<DiffResult>,
    pub config: DiffHtmlExportConfig,
    pub output_path: PathBuf,
}

/// Result metadata returned after writing an HTML diff report to disk.
#[derive(Debug, Clone)]
pub struct DiffHtmlExportResult {
    pub output_path: PathBuf,
    pub bytes_written: u64,
    pub summary: DiffHtmlExportSummary,
}

struct CountingWriter<W> {
    inner: W,
    bytes_written: u64,
}

impl<W: Write> CountingWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, bytes_written: 0 }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.bytes_written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn display_name_from_path(path: &Path, fallback: Option<&str>) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| fallback.map(str::to_string))
        .unwrap_or_else(|| path.display().to_string())
}

/// Opens a binary file into a `Buffer`, using memory mapping for non-empty files.
pub fn load_binary_buffer(path: &Path) -> Result<Buffer, DiffServiceError> {
    let file = File::open(path).map_err(|source| DiffServiceError::OpenFile {
        path: path.to_path_buf(),
        source,
    })?;
    let metadata = file.metadata().map_err(|source| DiffServiceError::ReadMetadata {
        path: path.to_path_buf(),
        source,
    })?;
    if metadata.is_dir() {
        return Err(DiffServiceError::IsDirectory { path: path.to_path_buf() });
    }
    if metadata.len() == 0 {
        return Ok(Buffer::empty());
    }
    // SAFETY: Memory mapping the opened file is safe as long as the file is not
    // concurrently truncated or modified outside this process. Buffer encapsulates
    // read-only access to this memory mapping.
    let mmap = unsafe { memmap2::MmapOptions::new().map(&file) }.map_err(|source| DiffServiceError::MemoryMap {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(Buffer::from_mmap(mmap))
}

/// Synchronously generates and writes an HTML diff report from two document snapshots.
pub fn execute_diff_html_export(request: DiffExportRequest) -> Result<DiffHtmlExportResult, DiffServiceError> {
    let left_data = request.left.buffer.data();
    let right_data = request.right.buffer.data();
    let diff = request.diff_result.unwrap_or_else(|| compute_simple_diff(left_data, right_data));

    let (left_sha, left_crc, right_sha, right_crc) = if request.config.settings.include_checksums {
        (
            Some(sha256(left_data)),
            Some(crc32(left_data)),
            Some(sha256(right_data)),
            Some(crc32(right_data)),
        )
    } else {
        (None, None, None, None)
    };

    let left_name = display_name_from_path(&request.left.path, request.left.fallback_name.as_deref());
    let right_name = display_name_from_path(&request.right.path, request.right.fallback_name.as_deref());
    let left_full = request.config.settings.include_full_paths.then(|| request.left.path.display().to_string());
    let right_full = request.config.settings.include_full_paths.then(|| request.right.path.display().to_string());

    let left_input = DiffHtmlSideInput {
        display_name: &left_name,
        full_path: left_full.as_deref(),
        data: left_data,
        address_map: &request.left.address_map,
        is_dirty: request.left.is_dirty,
        is_read_only: request.left.is_read_only,
        sha256: left_sha,
        crc32: left_crc,
    };
    let right_input = DiffHtmlSideInput {
        display_name: &right_name,
        full_path: right_full.as_deref(),
        data: right_data,
        address_map: &request.right.address_map,
        is_dirty: request.right.is_dirty,
        is_read_only: request.right.is_read_only,
        sha256: right_sha,
        crc32: right_crc,
    };

    if let Some(parent) = request.output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|source| DiffServiceError::CreateOutputDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let file = File::create(&request.output_path).map_err(|source| DiffServiceError::CreateOutputFile {
        path: request.output_path.clone(),
        source,
    })?;
    let mut writer = CountingWriter::new(BufWriter::new(file));
    let summary = write_diff_html(&mut writer, &left_input, &right_input, &diff, &request.config).map_err(|source| DiffServiceError::WriteReport {
        path: request.output_path.clone(),
        source,
    })?;
    writer.flush().map_err(|source| DiffServiceError::FlushReport {
        path: request.output_path.clone(),
        source,
    })?;

    Ok(DiffHtmlExportResult {
        output_path: request.output_path,
        bytes_written: writer.bytes_written,
        summary,
    })
}

/// Headless diff HTML export operating directly on two filesystem paths without requiring GPUI.
pub fn export_diff_html_from_paths(
    left_path: &Path,
    right_path: &Path,
    output_path: &Path,
    config: DiffHtmlExportConfig,
) -> Result<DiffHtmlExportResult, DiffServiceError> {
    let left_canonical = left_path.canonicalize().unwrap_or_else(|_| left_path.to_path_buf());
    let right_canonical = right_path.canonicalize().unwrap_or_else(|_| right_path.to_path_buf());

    let left_buf = load_binary_buffer(&left_canonical)?;
    let right_buf = load_binary_buffer(&right_canonical)?;

    execute_diff_html_export(DiffExportRequest {
        left: DiffExportSideSnapshot {
            path: left_canonical,
            fallback_name: None,
            buffer: left_buf,
            address_map: AddressMap::default(),
            is_dirty: false,
            is_read_only: true,
        },
        right: DiffExportSideSnapshot {
            path: right_canonical,
            fallback_name: None,
            buffer: right_buf,
            address_map: AddressMap::default(),
            is_dirty: false,
            is_read_only: true,
        },
        diff_result: None,
        config,
        output_path: output_path.to_path_buf(),
    })
}

/// Opens a generated file in the platform's default browser / handler.
pub fn open_file_in_browser(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// A service for asynchronously computing diffs and exporting diff reports between documents.
#[derive(Debug, Clone, Default)]
pub struct DiffService;

impl DiffService {
    /// Creates a new `DiffService` instance.
    pub fn new() -> Self {
        Self
    }

    /// Asynchronously computes a simple byte diff between two documents.
    ///
    /// Locks on the documents are held only briefly to snapshot their buffers,
    /// ensuring background diff computation does not block other readers or writers.
    pub fn compute_diff(&self, left: Arc<RwLock<Document>>, right: Arc<RwLock<Document>>, cx: &App) -> Task<DiffResult> {
        let (left_buf, right_buf) = snapshot_diff_buffers(&left, &right);
        cx.background_executor()
            .spawn(async move { compute_simple_diff(left_buf.data(), right_buf.data()) })
    }

    /// Asynchronously generates and writes an HTML diff report on a background executor.
    pub fn export_diff_html(&self, request: DiffExportRequest, cx: &App) -> Task<Result<DiffHtmlExportResult, DiffServiceError>> {
        cx.background_executor().spawn(async move { execute_diff_html_export(request) })
    }
}

fn snapshot_diff_buffers(left: &Arc<RwLock<Document>>, right: &Arc<RwLock<Document>>) -> (Buffer, Buffer) {
    snapshot_diff_buffers_with(left, right, || {})
}

fn snapshot_diff_buffers_with(left: &Arc<RwLock<Document>>, right: &Arc<RwLock<Document>>, on_before_right_lock: impl FnOnce()) -> (Buffer, Buffer) {
    let left_buf = left.read().expect("left document read lock").buffer().clone();
    if Arc::ptr_eq(left, right) {
        return (left_buf.clone(), left_buf);
    }
    on_before_right_lock();
    let right_buf = right.read().expect("right document read lock").buffer().clone();
    (left_buf, right_buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::diff_export::{DiffHtmlDisplayConfig, DiffHtmlExportSettings, DiffHtmlPalette};
    use crate::core::format::HexCase;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
            let path = std::env::temp_dir().join(format!("xvw-diff-service-{label}-{}-{nonce}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn test_config(interactive: bool) -> DiffHtmlExportConfig {
        let settings = DiffHtmlExportSettings {
            interactive,
            ..Default::default()
        };
        DiffHtmlExportConfig {
            settings,
            display: DiffHtmlDisplayConfig::standard_hex(HexCase::Lower),
            palette: DiffHtmlPalette::default_light(),
            generated_at_utc: "2026-12-05 12:00:00 UTC".to_string(),
        }
    }

    #[test]
    fn test_diff_service_new() {
        let service = DiffService::new();
        let _cloned = service.clone();
        assert_eq!(format!("{service:?}"), "DiffService");
    }

    #[test]
    fn test_compute_diff_snapshot() {
        let left_doc = Arc::new(RwLock::new(Document::new(PathBuf::from("left.bin"), Buffer::new(vec![0x01, 0x02, 0x03]))));
        let right_doc = Arc::new(RwLock::new(Document::new(PathBuf::from("right.bin"), Buffer::new(vec![0x01, 0xFF, 0x03]))));

        let (left_buf, right_buf) = snapshot_diff_buffers(&left_doc, &right_doc);
        let diff = compute_simple_diff(left_buf.data(), right_buf.data());

        assert_eq!(diff.chunks.len(), 3);
    }

    #[test]
    fn test_snapshot_diff_buffers_releases_left_lock_before_locking_right() {
        let left_doc = Arc::new(RwLock::new(Document::new(PathBuf::from("left.bin"), Buffer::new(vec![0x01, 0x02]))));
        let right_doc = Arc::new(RwLock::new(Document::new(PathBuf::from("right.bin"), Buffer::new(vec![0x03, 0x04]))));

        let mut left_lock_released = false;
        let (left_buf, right_buf) = snapshot_diff_buffers_with(&left_doc, &right_doc, || {
            left_lock_released = left_doc.try_write().is_ok();
        });

        assert!(
            left_lock_released,
            "left document read lock must be released before acquiring right document read lock"
        );
        assert_eq!(left_buf.data(), &[0x01, 0x02]);
        assert_eq!(right_buf.data(), &[0x03, 0x04]);
    }

    #[test]
    fn test_snapshot_diff_buffers_same_document_avoids_reentrant_read_lock() {
        let doc = Arc::new(RwLock::new(Document::new(PathBuf::from("same.bin"), Buffer::new(vec![0xAA, 0xBB, 0xCC]))));

        let mut second_lock_attempted = false;
        let (left_buf, right_buf) = snapshot_diff_buffers_with(&doc, &doc, || {
            second_lock_attempted = true;
        });

        assert!(
            !second_lock_attempted,
            "comparing the same Arc<RwLock<Document>> must snapshot once instead of re-entering read()"
        );
        assert!(std::ptr::eq(left_buf.data().as_ptr(), right_buf.data().as_ptr()));
        assert_eq!(left_buf.data(), &[0xAA, 0xBB, 0xCC]);
    }

    #[test]
    fn test_export_diff_html_from_paths_differing_and_static_mode() {
        let dir = TempDirGuard::new("differing");
        let left_path = dir.path.join("left.bin");
        let right_path = dir.path.join("right.bin");
        let out_interactive = dir.path.join("nested/report_interactive.html");
        let out_static = dir.path.join("report_static.html");

        std::fs::write(&left_path, b"Hello World\x00\x01\x02").expect("write left");
        std::fs::write(&right_path, b"Hello Rust!\x00\xFF\x02").expect("write right");

        let res_int = export_diff_html_from_paths(&left_path, &right_path, &out_interactive, test_config(true)).expect("interactive export");
        assert!(res_int.bytes_written > 0);
        assert!(res_int.summary.stats.total_diff_bytes > 0);
        let html_int = std::fs::read_to_string(&out_interactive).expect("read interactive html");
        assert!(html_int.contains("<script>"));
        assert!(html_int.contains("left.bin"));
        assert!(html_int.contains("right.bin"));

        let res_static = export_diff_html_from_paths(&left_path, &right_path, &out_static, test_config(false)).expect("static export");
        assert!(res_static.bytes_written > 0);
        let html_static = std::fs::read_to_string(&out_static).expect("read static html");
        assert!(!html_static.contains("<script>"));
    }

    #[test]
    fn test_export_diff_html_from_paths_identical_and_empty() {
        let dir = TempDirGuard::new("identical-empty");
        let a_path = dir.path.join("a.bin");
        let b_path = dir.path.join("b.bin");
        let empty_a = dir.path.join("empty_a.bin");
        let empty_b = dir.path.join("empty_b.bin");
        let out_same = dir.path.join("same.html");
        let out_empty = dir.path.join("empty.html");

        std::fs::write(&a_path, b"SAME_CONTENT").expect("write a");
        std::fs::write(&b_path, b"SAME_CONTENT").expect("write b");
        std::fs::write(&empty_a, b"").expect("write empty_a");
        std::fs::write(&empty_b, b"").expect("write empty_b");

        let res_same = export_diff_html_from_paths(&a_path, &b_path, &out_same, test_config(true)).expect("same export");
        assert_eq!(res_same.summary.stats.total_diff_bytes, 0);
        let html_same = std::fs::read_to_string(&out_same).expect("read same html");
        assert!(html_same.contains("Identical"));

        let res_empty = export_diff_html_from_paths(&empty_a, &empty_b, &out_empty, test_config(true)).expect("empty export");
        assert_eq!(res_empty.summary.stats.max_len, 0);
        let html_empty = std::fs::read_to_string(&out_empty).expect("read empty html");
        assert!(html_empty.contains("Both files are empty (0 bytes)."));
    }

    #[test]
    fn test_export_diff_html_from_paths_missing_input_returns_error() {
        let dir = TempDirGuard::new("missing");
        let missing = dir.path.join("does_not_exist.bin");
        let existing = dir.path.join("exists.bin");
        let out = dir.path.join("out.html");
        std::fs::write(&existing, b"123").expect("write existing");

        let err = export_diff_html_from_paths(&missing, &existing, &out, test_config(true)).expect_err("missing input must error");
        assert!(matches!(err, DiffServiceError::OpenFile { .. }), "expected OpenFile error, got {err:?}");
        assert!(!out.exists());
    }
}
