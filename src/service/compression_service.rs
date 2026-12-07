use crate::core::buffer::Buffer;
use crate::core::compression::{
    CompressionAlgorithm, CompressionError, CompressionScanResult, build_decompressed_document_path_with, decompress_stream_at_cancellable,
    find_compressed_streams_segmented,
};
use crate::core::format::HexCase;
use gpui_kit::{App, Task};
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// A service for asynchronously scanning and decompressing embedded compressed streams
/// and resolving collision-free virtual paths for newly created decompressed documents.
#[derive(Debug, Clone, Default)]
pub struct CompressionService;

impl CompressionService {
    /// Creates a new [`CompressionService`] instance.
    pub fn new() -> Self {
        Self
    }

    /// Scans `buffer` across `segments` for `algorithm` streams on a background thread with cooperative cancellation.
    #[allow(dead_code)]
    pub fn scan_document(
        &self,
        algorithm: CompressionAlgorithm,
        buffer: Buffer,
        segments: Vec<Range<usize>>,
        max_results: usize,
        cancel: Arc<AtomicBool>,
        cx: &App,
    ) -> Task<CompressionScanResult> {
        self.scan_document_with(algorithm, buffer, segments, max_results, cancel, |result| result, cx)
    }

    /// Scans `buffer` across `segments` for `algorithm` streams on a background thread and transforms the
    /// [`CompressionScanResult`] on the same worker thread before returning to the caller.
    #[allow(clippy::too_many_arguments)]
    pub fn scan_document_with<T: Send + 'static>(
        &self,
        algorithm: CompressionAlgorithm,
        buffer: Buffer,
        segments: Vec<Range<usize>>,
        max_results: usize,
        cancel: Arc<AtomicBool>,
        transform: impl FnOnce(CompressionScanResult) -> T + Send + 'static,
        cx: &App,
    ) -> Task<T> {
        cx.background_executor().spawn(async move {
            let result = find_compressed_streams_segmented(algorithm, buffer.data(), &segments, max_results, Some(&cancel));
            transform(result)
        })
    }

    /// Decompresses the compressed stream starting at `offset` on a background thread and returns a [`Buffer`].
    #[allow(clippy::too_many_arguments)]
    pub fn decompress_stream(
        &self,
        algorithm: CompressionAlgorithm,
        buffer: Buffer,
        offset: usize,
        compressed_len: usize,
        expected_decompressed_len: Option<usize>,
        cancel: Arc<AtomicBool>,
        cx: &App,
    ) -> Task<Result<Buffer, CompressionError>> {
        cx.background_executor().spawn(async move {
            let bytes = decompress_stream_at_cancellable(algorithm, buffer.data(), offset, Some(compressed_len), expected_decompressed_len, Some(&cancel))?;
            Ok(Buffer::new(bytes))
        })
    }

    /// Resolves a collision-free virtual path for a newly opened decompressed document.
    ///
    /// Normalizes open tab paths and the source parent directory once up front so candidate checks
    /// run in O(1) without repeated `canonicalize()` syscalls per candidate.
    pub fn resolve_unique_decompressed_path(
        &self,
        algorithm: CompressionAlgorithm,
        source_path: &Path,
        address: usize,
        hex_case: HexCase,
        open_paths: &[PathBuf],
    ) -> PathBuf {
        resolve_unique_decompressed_path_with(algorithm, source_path, address, hex_case, open_paths, |p| p.exists())
    }
}

fn normalize_path_with_parent(path: &Path) -> Option<PathBuf> {
    if let Ok(canonical) = path.canonicalize() {
        return Some(canonical);
    }
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty())?;
    let file_name = path.file_name()?;
    let canonical_parent = parent.canonicalize().ok()?;
    Some(canonical_parent.join(file_name))
}

fn resolve_unique_decompressed_path_with(
    algorithm: CompressionAlgorithm,
    source_path: &Path,
    address: usize,
    hex_case: HexCase,
    open_paths: &[PathBuf],
    exists_on_disk: impl Fn(&Path) -> bool,
) -> PathBuf {
    let mut taken: HashSet<PathBuf> = HashSet::with_capacity(open_paths.len() * 2);
    for open in open_paths {
        taken.insert(open.clone());
        if let Some(normalized) = normalize_path_with_parent(open) {
            taken.insert(normalized);
        }
    }

    let source_parent = source_path.parent().filter(|p| !p.as_os_str().is_empty());
    let canonical_parent = source_parent
        .and_then(|parent| parent.canonicalize().ok())
        .filter(|canon| Some(canon.as_path()) != source_parent);

    build_decompressed_document_path_with(algorithm, source_path, address, hex_case, |candidate| {
        if taken.contains(candidate) {
            return true;
        }
        if let Some(canon_dir) = &canonical_parent
            && let Some(file_name) = candidate.file_name()
            && taken.contains(&canon_dir.join(file_name))
        {
            return true;
        }
        exists_on_disk(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compression_service_new() {
        let service = CompressionService::new();
        let _cloned = service.clone();
        assert_eq!(format!("{service:?}"), "CompressionService");
    }

    #[test]
    fn test_resolve_unique_decompressed_path_avoids_open_and_disk_collisions() {
        let source = Path::new("/nonexistent-xvw-dir/firmware.bin");
        let first = resolve_unique_decompressed_path_with(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &[], |_| false);
        assert_eq!(first, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040.bin"));

        let open = vec![first.clone()];
        let second = resolve_unique_decompressed_path_with(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &open, |_| false);
        assert_eq!(second, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040_2.bin"));

        let third = resolve_unique_decompressed_path_with(CompressionAlgorithm::Zlib, source, 0x1040, HexCase::Lower, &open, |p| p == second.as_path());
        assert_eq!(third, PathBuf::from("/nonexistent-xvw-dir/firmware_zlib_0x1040_3.bin"));

        let zstd_first = resolve_unique_decompressed_path_with(CompressionAlgorithm::Zstd, source, 0x1040, HexCase::Lower, &open, |_| false);
        assert_eq!(zstd_first, PathBuf::from("/nonexistent-xvw-dir/firmware_zstd_0x1040.bin"));

        let zstd_open = vec![zstd_first];
        let zstd_second = resolve_unique_decompressed_path_with(CompressionAlgorithm::Zstd, source, 0x1040, HexCase::Lower, &zstd_open, |_| false);
        assert_eq!(zstd_second, PathBuf::from("/nonexistent-xvw-dir/firmware_zstd_0x1040_2.bin"));

        let gzip_first = resolve_unique_decompressed_path_with(CompressionAlgorithm::Gzip, source, 0x1040, HexCase::Lower, &open, |_| false);
        assert_eq!(gzip_first, PathBuf::from("/nonexistent-xvw-dir/firmware_gzip_0x1040.bin"));

        let gzip_open = vec![gzip_first];
        let gzip_second = resolve_unique_decompressed_path_with(CompressionAlgorithm::Gzip, source, 0x1040, HexCase::Lower, &gzip_open, |_| false);
        assert_eq!(gzip_second, PathBuf::from("/nonexistent-xvw-dir/firmware_gzip_0x1040_2.bin"));

        let deflate_first = resolve_unique_decompressed_path_with(CompressionAlgorithm::RawDeflate, source, 0x1040, HexCase::Lower, &open, |_| false);
        assert_eq!(deflate_first, PathBuf::from("/nonexistent-xvw-dir/firmware_deflate_0x1040.bin"));

        let deflate_open = vec![deflate_first];
        let deflate_second = resolve_unique_decompressed_path_with(CompressionAlgorithm::RawDeflate, source, 0x1040, HexCase::Lower, &deflate_open, |_| false);
        assert_eq!(deflate_second, PathBuf::from("/nonexistent-xvw-dir/firmware_deflate_0x1040_2.bin"));

        let base64_first = resolve_unique_decompressed_path_with(CompressionAlgorithm::Base64, source, 0x1040, HexCase::Lower, &open, |_| false);
        assert_eq!(base64_first, PathBuf::from("/nonexistent-xvw-dir/firmware_base64_0x1040.bin"));

        let base64_open = vec![base64_first];
        let base64_second = resolve_unique_decompressed_path_with(CompressionAlgorithm::Base64, source, 0x1040, HexCase::Lower, &base64_open, |_| false);
        assert_eq!(base64_second, PathBuf::from("/nonexistent-xvw-dir/firmware_base64_0x1040_2.bin"));
    }
}
