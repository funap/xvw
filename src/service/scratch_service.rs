use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const APPLICATION_CONFIG_DIRECTORY: &str = "xvw";
const SCRATCHES_DIRECTORY: &str = "scratches";

/// Typed errors returned by [`ScratchService`] filesystem operations.
#[derive(Debug)]
pub enum ScratchServiceError {
    ConfigDirNotFound,
    NoParentDirectory,
    Io(std::io::Error),
}

impl std::fmt::Display for ScratchServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ScratchServiceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::ConfigDirNotFound | Self::NoParentDirectory => None,
        }
    }
}

impl From<std::io::Error> for ScratchServiceError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

/// Information about a saved scratchpad file on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScratchEntry {
    pub id: Option<usize>,
    pub filename: String,
    pub path: PathBuf,
    /// Heading extracted from the Markdown content, or `None` when no heading exists.
    pub title: Option<String>,
    pub modified: Option<SystemTime>,
    pub target_file: Option<PathBuf>,
}

pub struct ScratchService;

impl ScratchService {
    /// Returns the directory path used to persist scratchpad files on this platform.
    pub fn scratches_dir() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join(APPLICATION_CONFIG_DIRECTORY).join(SCRATCHES_DIRECTORY))
    }

    /// Ensures the scratchpad persistence directory exists, returning its path.
    pub fn ensure_scratches_dir() -> Result<PathBuf, ScratchServiceError> {
        let dir = Self::scratches_dir().ok_or(ScratchServiceError::ConfigDirNotFound)?;
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Computes the default file path for a scratchpad given its numerical ID (`scratch_{id}.md`).
    pub fn scratch_file_path(id: usize) -> Option<PathBuf> {
        Self::scratches_dir().map(|dir| dir.join(format!("scratch_{id}.md")))
    }

    /// Extracts the numerical ID from a file name following the `scratch_{id}.md` convention.
    pub fn extract_id_from_filename(filename: &str) -> Option<usize> {
        crate::core::scratch::extract_id_from_filename(filename)
    }

    /// Extracts the linked `target_file` path from YAML frontmatter in markdown content.
    pub fn extract_target_file(content: &str) -> Option<PathBuf> {
        crate::core::scratch::extract_target_file(content)
    }

    /// Extracts the first Markdown heading from content, ignoring YAML frontmatter.
    pub fn extract_title(content: &str) -> Option<String> {
        crate::core::scratch::extract_title(content)
    }

    /// Generates markdown content with YAML frontmatter linking to `target_file`,
    /// or simple heading markdown if `target_file` is None.
    pub fn format_scratch_content(target_file: Option<&Path>, custom_title: Option<&str>) -> String {
        crate::core::scratch::format_scratch_content(target_file, custom_title)
    }

    /// Returns true if two file paths refer to the same target file.
    pub fn is_same_target_file(path_a: &Path, path_b: &Path) -> bool {
        if crate::core::scratch::is_same_target_file(path_a, path_b) {
            return true;
        }
        if path_a.as_os_str().is_empty() || path_b.as_os_str().is_empty() {
            return false;
        }
        matches!((path_a.canonicalize(), path_b.canonicalize()), (Ok(canon_a), Ok(canon_b)) if canon_a == canon_b)
    }

    /// Determines the next available scratchpad ID considering existing files on disk and open tabs.
    pub fn next_available_id(open_ids: &[usize]) -> usize {
        let dir = Self::scratches_dir();
        Self::next_available_id_in(dir.as_deref(), open_ids)
    }

    fn next_available_id_in(dir: Option<&Path>, open_ids: &[usize]) -> usize {
        let mut max_id = 0;
        for &id in open_ids {
            if id > max_id {
                max_id = id;
            }
        }

        if let Some(dir) = dir
            && let Ok(entries) = fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                if let Ok(name) = entry.file_name().into_string()
                    && let Some(id) = Self::extract_id_from_filename(&name)
                    && id > max_id
                {
                    max_id = id;
                }
            }
        }

        max_id + 1
    }

    /// Scans the `scratches/` directory and returns all Markdown scratchpad files,
    /// sorted by modification time descending (most recently updated first).
    pub fn list_scratches() -> Vec<ScratchEntry> {
        let Some(dir) = Self::scratches_dir() else {
            return Vec::new();
        };
        Self::list_scratches_in(&dir)
    }

    fn list_scratches_in(dir: &Path) -> Vec<ScratchEntry> {
        if !dir.exists() {
            return Vec::new();
        }

        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };

        let mut results = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }

            let is_md = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
            if !is_md {
                continue;
            }

            let filename = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let id = Self::extract_id_from_filename(&filename);

            let content = read_scratch_header_prefix(&path);
            let title = Self::extract_title(&content);
            let modified = meta.modified().ok();
            let target_file = Self::extract_target_file(&content);

            results.push(ScratchEntry {
                id,
                filename,
                path,
                title,
                modified,
                target_file,
            });
        }

        results.sort_by(|a, b| match (a.modified, b.modified) {
            (Some(ta), Some(tb)) => tb.cmp(&ta),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.filename.cmp(&b.filename),
        });

        results
    }

    /// Loads the text content of a scratchpad file.
    pub fn load_scratch(path: &Path) -> Result<String, ScratchServiceError> {
        Ok(fs::read_to_string(path)?)
    }

    /// Atomically saves content to the target path using a temporary file in the same directory.
    pub fn save_scratch_atomic(path: &Path, content: &str) -> Result<(), ScratchServiceError> {
        let parent = path.parent().ok_or(ScratchServiceError::NoParentDirectory)?;
        fs::create_dir_all(parent)?;

        let temp_filename = format!(
            ".tmp_{}_{}_{}",
            std::process::id(),
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0),
            path.file_name().and_then(|n| n.to_str()).unwrap_or("scratch")
        );
        let temp_path = parent.join(temp_filename);

        fs::write(&temp_path, content)?;
        if let Err(err) = fs::rename(&temp_path, path) {
            let _ = fs::remove_file(&temp_path);
            return Err(ScratchServiceError::Io(err));
        }

        Ok(())
    }

    /// Deletes a scratchpad file from disk, treating an already-missing file as success.
    pub fn delete_scratch(path: &Path) -> Result<(), ScratchServiceError> {
        delete_scratch_with(path, |target| fs::remove_file(target))
    }
}

fn delete_scratch_with(path: &Path, remove_file: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<(), ScratchServiceError> {
    match remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

const SCRATCH_HEADER_SCAN_BYTES: usize = 8 * 1024;

/// Reads at most `SCRATCH_HEADER_SCAN_BYTES` from the start of a scratchpad file,
/// trimming any incomplete trailing UTF-8 sequence caused by the byte cap.
fn read_scratch_header_prefix(path: &Path) -> String {
    use std::io::Read as _;

    let Ok(file) = fs::File::open(path) else {
        return String::new();
    };
    let mut buf = Vec::with_capacity(SCRATCH_HEADER_SCAN_BYTES.min(4096));
    if file.take(SCRATCH_HEADER_SCAN_BYTES as u64).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    match std::str::from_utf8(&buf) {
        Ok(_) => String::from_utf8(buf).unwrap_or_default(),
        Err(err) if err.error_len().is_none() => {
            let valid_up_to = err.valid_up_to();
            buf.truncate(valid_up_to);
            String::from_utf8(buf).unwrap_or_default()
        }
        Err(_) => String::from_utf8_lossy(&buf).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::ScratchService;

    #[test]
    fn test_extract_title_h1() {
        let content = "# My Scratchpad Title\n\nSome notes here.";
        assert_eq!(ScratchService::extract_title(content), Some("My Scratchpad Title".to_string()));
    }

    #[test]
    fn test_extract_title_h2_with_leading_spaces() {
        let content = "\n\n   ## Secondary Header\nBody text";
        assert_eq!(ScratchService::extract_title(content), Some("Secondary Header".to_string()));
    }

    #[test]
    fn test_extract_title_no_heading() {
        let content = "Just plain text without any heading.\nLine 2";
        assert_eq!(ScratchService::extract_title(content), None);
    }

    #[test]
    fn test_extract_title_empty() {
        assert_eq!(ScratchService::extract_title(""), None);
        assert_eq!(ScratchService::extract_title("   #   \n"), None);
    }

    #[test]
    fn test_extract_id_from_filename() {
        assert_eq!(ScratchService::extract_id_from_filename("scratch_1.md"), Some(1));
        assert_eq!(ScratchService::extract_id_from_filename("scratch_42.md"), Some(42));
        assert_eq!(ScratchService::extract_id_from_filename("scratch_100.MD"), Some(100));
        assert_eq!(ScratchService::extract_id_from_filename("scratch_.md"), None);
        assert_eq!(ScratchService::extract_id_from_filename("scratch_abc.md"), None);
        assert_eq!(ScratchService::extract_id_from_filename("other_file.md"), None);
        assert_eq!(ScratchService::extract_id_from_filename("scratch_1.txt"), None);
    }

    #[test]
    fn test_next_available_id_empty() {
        let id = ScratchService::next_available_id(&[]);
        assert!(id >= 1);
    }

    #[test]
    fn test_next_available_id_with_open_ids() {
        let id = ScratchService::next_available_id(&[1, 5, 3]);
        assert!(id >= 6);
    }

    #[test]
    fn test_atomic_save_and_load_scratch() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_scratch_{}", std::process::id()));
        let file_path = temp_dir.join("scratch_999.md");

        let content = "# Test Protocol\n\nData notes 123";
        let res = ScratchService::save_scratch_atomic(&file_path, content);
        assert!(res.is_ok());

        let loaded = ScratchService::load_scratch(&file_path).unwrap();
        assert_eq!(loaded, content);

        let del_res = ScratchService::delete_scratch(&file_path);
        assert!(del_res.is_ok());
        assert!(!file_path.exists());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_sequential_scratch_creation_and_title_handling() {
        let temp_dir = std::env::temp_dir().join(format!("xvw_test_seq_scratch_{}", std::process::id()));
        let file1 = temp_dir.join("scratch_1.md");
        let file2 = temp_dir.join("scratch_2.md");

        // Both have the same default title "# Scratchpad"
        let default_content = "# Scratchpad\n\nNotes";
        assert!(ScratchService::save_scratch_atomic(&file1, default_content).is_ok());
        assert!(ScratchService::save_scratch_atomic(&file2, default_content).is_ok());

        assert_eq!(ScratchService::extract_title(default_content), Some("Scratchpad".to_string()));
        assert_eq!(ScratchService::extract_id_from_filename("scratch_1.md"), Some(1));
        assert_eq!(ScratchService::extract_id_from_filename("scratch_2.md"), Some(2));

        // When open_ids has [1, 2], next_available_id should be at least 3
        let next_id = ScratchService::next_available_id(&[1, 2]);
        assert!(next_id >= 3);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_extract_target_file() {
        use std::path::PathBuf;

        let content = "---\ntarget_file: /path/to/firmware.bin\n---\n# Notes";
        assert_eq!(ScratchService::extract_target_file(content), Some(PathBuf::from("/path/to/firmware.bin")));

        let with_sha = "---\ntarget_file: /path/to/firmware.bin\nsha256: e3b0c44298\n---\n# Notes";
        assert_eq!(ScratchService::extract_target_file(with_sha), Some(PathBuf::from("/path/to/firmware.bin")));

        let quoted = "---\ntarget_file: \"/path with spaces/firmware.bin\"\n---\n# Notes";
        assert_eq!(
            ScratchService::extract_target_file(quoted),
            Some(PathBuf::from("/path with spaces/firmware.bin"))
        );

        let empty_target = "---\ntarget_file: \"\"\n---\n# Notes";
        assert_eq!(ScratchService::extract_target_file(empty_target), None);

        let no_target = "---\nother_prop: 123\n---\n# Notes";
        assert_eq!(ScratchService::extract_target_file(no_target), None);

        let plain = "# Notes without frontmatter";
        assert_eq!(ScratchService::extract_target_file(plain), None);
    }

    #[test]
    fn test_extract_title_with_frontmatter_comment() {
        let content = "---\ntarget_file: /path/to/firmware.bin\n# This is a YAML comment\n---\n# Actual Title\n";
        assert_eq!(ScratchService::extract_title(content), Some("Actual Title".to_string()));
    }

    #[test]
    fn test_format_scratch_content() {
        use std::path::Path;

        let formatted_with_target = ScratchService::format_scratch_content(Some(Path::new("/path/to/firmware.bin")), Some("Firmware Bootloader Notes"));
        assert_eq!(
            formatted_with_target,
            "---\ntarget_file: /path/to/firmware.bin\n---\n# Firmware Bootloader Notes\n"
        );

        let formatted_default_title = ScratchService::format_scratch_content(Some(Path::new("/path/to/firmware.bin")), None);
        assert_eq!(formatted_default_title, "---\ntarget_file: /path/to/firmware.bin\n---\n# firmware.bin\n");

        let formatted_no_target = ScratchService::format_scratch_content(None, Some("Custom Title"));
        assert_eq!(formatted_no_target, "# Custom Title\n");

        let formatted_default = ScratchService::format_scratch_content(None, None);
        assert_eq!(formatted_default, "# Scratchpad\n");

        // Special characters in path (e.g., hash, spaces) must round-trip correctly
        let special_path = Path::new("/path/with space/#1/firmware.bin");
        let formatted_special = ScratchService::format_scratch_content(Some(special_path), None);
        let extracted_special = ScratchService::extract_target_file(&formatted_special);
        assert_eq!(extracted_special, Some(special_path.to_path_buf()));
    }

    #[test]
    fn test_is_same_target_file() {
        use std::path::Path;

        assert!(ScratchService::is_same_target_file(
            Path::new("/foo/bar/firmware.bin"),
            Path::new("/foo/bar/firmware.bin")
        ));
        assert!(ScratchService::is_same_target_file(
            Path::new("firmware.bin"),
            Path::new("/foo/bar/firmware.bin")
        ));
        assert!(ScratchService::is_same_target_file(
            Path::new("./bar/firmware.bin"),
            Path::new("/foo/bar/firmware.bin")
        ));
        assert!(!ScratchService::is_same_target_file(
            Path::new("/foo/bar/firmware.bin"),
            Path::new("/foo/bar/other.bin")
        ));
        assert!(!ScratchService::is_same_target_file(Path::new("other.bin"), Path::new("/foo/bar/firmware.bin")));

        // Empty paths must return false
        assert!(!ScratchService::is_same_target_file(Path::new(""), Path::new("/foo/bar/firmware.bin")));
        assert!(!ScratchService::is_same_target_file(Path::new("/foo/bar/firmware.bin"), Path::new("")));
        assert!(!ScratchService::is_same_target_file(Path::new(""), Path::new("")));
    }

    struct TempDirGuard(std::path::PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            use std::time::{SystemTime, UNIX_EPOCH};
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
            let path = std::env::temp_dir().join(format!("xvw_scratch_service_{label}_{}_{nonce}", std::process::id()));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_read_scratch_header_prefix_bounds_bytes_and_preserves_utf8_boundaries() {
        let dir = TempDirGuard::new("bounded-utf8");
        let file_path = dir.0.join("scratch_7.md");

        // Build a large (~32 KiB) Markdown file with 3-byte Japanese UTF-8 characters so the
        // 8 KiB cutoff lands inside a multi-byte character.
        let mut content = String::from("---\ntarget_file: /fw/image.bin\n---\n# 日本語タイトル\n\n");
        while content.len() < super::SCRATCH_HEADER_SCAN_BYTES * 4 {
            content.push_str("あいうえおかきくけこ");
        }
        if content.is_char_boundary(super::SCRATCH_HEADER_SCAN_BYTES) {
            content.insert(content.find("あ").expect("japanese payload"), ' ');
        }
        assert!(
            !content.is_char_boundary(super::SCRATCH_HEADER_SCAN_BYTES),
            "test fixture must cut inside a multi-byte UTF-8 character at the byte limit"
        );
        std::fs::write(&file_path, &content).expect("write large scratch");

        let prefix = super::read_scratch_header_prefix(&file_path);
        assert!(
            prefix.len() <= super::SCRATCH_HEADER_SCAN_BYTES,
            "header scan must read at most {} bytes, got {}",
            super::SCRATCH_HEADER_SCAN_BYTES,
            prefix.len()
        );
        assert!(!prefix.contains('\u{FFFD}'), "bounded UTF-8 slice must not produce replacement chars");
        assert_eq!(ScratchService::extract_title(&prefix), Some("日本語タイトル".to_string()));
        assert_eq!(ScratchService::extract_target_file(&prefix), Some(std::path::PathBuf::from("/fw/image.bin")));
    }

    #[test]
    fn test_list_scratches_in_and_next_available_id_in_are_deterministic() {
        let dir = TempDirGuard::new("list-and-next-id");
        std::fs::write(dir.0.join("scratch_2.md"), "---\ntarget_file: /a/fw.bin\n---\n# Second\n").expect("write scratch_2");
        std::fs::write(dir.0.join("scratch_5.md"), "# Fifth\nBody").expect("write scratch_5");
        std::fs::write(dir.0.join("notes.txt"), "# Ignored non-markdown").expect("write notes.txt");
        std::fs::create_dir(dir.0.join("subdir.md")).expect("create subdir");

        // Exact deterministic next_available_id checks isolated from host config_dir.
        assert_eq!(ScratchService::next_available_id_in(Some(&dir.0), &[]), 6);
        assert_eq!(ScratchService::next_available_id_in(Some(&dir.0), &[1, 9]), 10);
        assert_eq!(ScratchService::next_available_id_in(None, &[1, 3]), 4);

        let entries = ScratchService::list_scratches_in(&dir.0);
        assert_eq!(entries.len(), 2);
        let entry2 = entries.iter().find(|e| e.id == Some(2)).expect("scratch_2 entry");
        assert_eq!(entry2.title.as_deref(), Some("Second"));
        assert_eq!(entry2.target_file, Some(std::path::PathBuf::from("/a/fw.bin")));

        let entry5 = entries.iter().find(|e| e.id == Some(5)).expect("scratch_5 entry");
        assert_eq!(entry5.title.as_deref(), Some("Fifth"));
        assert_eq!(entry5.target_file, None);
    }

    #[test]
    fn test_delete_scratch_ignores_concurrent_not_found() {
        let dir = TempDirGuard::new("delete-toctou");
        let path = dir.0.join("scratch_1.md");
        std::fs::write(&path, "# Test\n").expect("seed file");

        let res = super::delete_scratch_with(&path, |_| Err(std::io::Error::new(std::io::ErrorKind::NotFound, "removed concurrently")));
        assert!(res.is_ok(), "NotFound during delete must be treated as already deleted: {res:?}");
    }

    #[test]
    fn test_delete_scratch_propagates_non_not_found_error() {
        let dir = TempDirGuard::new("delete-err");
        let path = dir.0.join("scratch_1.md");
        std::fs::write(&path, "# Test\n").expect("seed file");

        let res = super::delete_scratch_with(&path, |_| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied")));
        match res {
            Err(super::ScratchServiceError::Io(err)) => assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied),
            other => panic!("expected PermissionDenied Io error, got {other:?}"),
        }
    }

    #[test]
    fn test_delete_scratch_handles_missing_file_and_dangling_symlink() {
        let dir = TempDirGuard::new("delete-missing-and-symlink");
        let missing = dir.0.join("does_not_exist.md");
        assert!(ScratchService::delete_scratch(&missing).is_ok());

        #[cfg(unix)]
        {
            let link = dir.0.join("dangling_scratch.md");
            std::os::unix::fs::symlink(dir.0.join("missing_target.md"), &link).expect("create dangling symlink");
            assert!(link.symlink_metadata().is_ok(), "dangling symlink must exist before delete");
            ScratchService::delete_scratch(&link).expect("deleting dangling symlink must succeed");
            assert!(link.symlink_metadata().is_err(), "dangling symlink must be removed");
        }
    }
}
