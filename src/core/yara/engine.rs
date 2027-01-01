use super::model::{
    DEFAULT_MATCH_PREVIEW_MAX_CHARS, YaraCompileDiagnostic, YaraDiagnosticSeverity, YaraExternalVars, YaraMatchSpan, YaraMetaValue, YaraPatternMatch,
    YaraRuleMatch, YaraScanResult, format_match_preview,
};
use crate::core::checksum::sha256;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use yara_x::errors::SerializationError;
use yara_x::{Compiler, MetaValue, Rules, ScanError, Scanner, SourceCode};

const CACHE_MAGIC: &[u8; 8] = b"XVYARAC\0";
const CACHE_FORMAT_VERSION: u32 = 1;
const CACHE_HEADER_LEN: usize = CACHE_MAGIC.len() + size_of::<u32>() + 32;
const CACHE_ZSTD_LEVEL: i32 = 1;
const MAX_CACHE_UNCOMPRESSED_BYTES: usize = 512 * 1024 * 1024;

/// Errors returned while serializing or deserializing a cached [`CompiledYaraBundle`].
#[derive(Debug)]
pub enum YaraBundleCacheError {
    NoCompiledRules,
    InvalidHeader,
    UnsupportedVersion { expected: u32, actual: u32 },
    ChecksumMismatch,
    PayloadTooLarge,
    Compression(std::io::Error),
    Metadata(serde_json::Error),
    Rules(SerializationError),
}

impl Display for YaraBundleCacheError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCompiledRules => write!(f, "bundle contains no compiled rules"),
            Self::InvalidHeader => write!(f, "invalid YARA cache header"),
            Self::UnsupportedVersion { expected, actual } => {
                write!(f, "unsupported YARA cache version {actual} (expected {expected})")
            }
            Self::ChecksumMismatch => write!(f, "YARA cache checksum mismatch"),
            Self::PayloadTooLarge => write!(f, "YARA cache payload exceeds size limit"),
            Self::Compression(err) => write!(f, "YARA cache compression error: {err}"),
            Self::Metadata(err) => write!(f, "YARA cache metadata error: {err}"),
            Self::Rules(err) => write!(f, "YARA rules serialization error: {err}"),
        }
    }
}

impl Error for YaraBundleCacheError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Compression(err) => Some(err),
            Self::Metadata(err) => Some(err),
            Self::Rules(err) => Some(err),
            Self::NoCompiledRules | Self::InvalidHeader | Self::UnsupportedVersion { .. } | Self::ChecksumMismatch | Self::PayloadTooLarge => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SerializedBundleMeta {
    namespace_to_path: HashMap<String, PathBuf>,
    diagnostics: Vec<YaraCompileDiagnostic>,
    compiled_file_count: usize,
    skipped_file_count: usize,
}

/// In-memory YARA rule source passed to [`compile_sources`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YaraSourceInput {
    pub path: PathBuf,
    pub namespace: String,
    pub content: String,
}

/// Compilation flags controlling `yara_x::Compiler` behavior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YaraCompileOptions {
    pub relaxed_re_syntax: bool,
    pub inject_file_ext_vars: bool,
    pub allow_includes: bool,
}

impl Default for YaraCompileOptions {
    fn default() -> Self {
        Self {
            relaxed_re_syntax: true,
            inject_file_ext_vars: true,
            allow_includes: false,
        }
    }
}

/// Compiled `yara-x` rule bundle together with namespace provenance and diagnostics.
pub struct CompiledYaraBundle {
    rules: Option<Rules>,
    namespace_to_path: HashMap<String, PathBuf>,
    pub diagnostics: Vec<YaraCompileDiagnostic>,
    pub compiled_file_count: usize,
    pub skipped_file_count: usize,
}

impl CompiledYaraBundle {
    /// Creates an empty bundle containing only diagnostics (for example when all rule reads failed).
    pub fn empty(diagnostics: Vec<YaraCompileDiagnostic>, skipped_file_count: usize) -> Self {
        Self {
            rules: None,
            namespace_to_path: HashMap::new(),
            diagnostics,
            compiled_file_count: 0,
            skipped_file_count,
        }
    }

    /// Resolves the originating rule file path for a namespace, if known.
    pub fn source_path_for_namespace(&self, namespace: &str) -> Option<&PathBuf> {
        self.namespace_to_path.get(namespace)
    }

    /// Returns `true` when at least one valid rule set is compiled and ready to scan.
    pub fn has_rules(&self) -> bool {
        self.rules.is_some()
    }

    /// Serializes this compiled bundle into a checksummed, zstd-compressed binary payload.
    pub fn to_cache_bytes(&self) -> Result<Vec<u8>, YaraBundleCacheError> {
        let Some(rules) = &self.rules else {
            return Err(YaraBundleCacheError::NoCompiledRules);
        };
        let meta = SerializedBundleMeta {
            namespace_to_path: self.namespace_to_path.clone(),
            diagnostics: self.diagnostics.clone(),
            compiled_file_count: self.compiled_file_count,
            skipped_file_count: self.skipped_file_count,
        };
        let meta_json = serde_json::to_vec(&meta).map_err(YaraBundleCacheError::Metadata)?;
        let meta_len = u32::try_from(meta_json.len()).map_err(|_| YaraBundleCacheError::PayloadTooLarge)?;
        let rules_bytes = rules.serialize().map_err(YaraBundleCacheError::Rules)?;

        let mut raw = Vec::with_capacity(4 + meta_json.len() + rules_bytes.len());
        raw.extend_from_slice(&meta_len.to_le_bytes());
        raw.extend_from_slice(&meta_json);
        raw.extend_from_slice(&rules_bytes);

        let compressed = zstd::encode_all(raw.as_slice(), CACHE_ZSTD_LEVEL).map_err(YaraBundleCacheError::Compression)?;
        let digest = sha256(&compressed);

        let mut out = Vec::with_capacity(CACHE_HEADER_LEN + compressed.len());
        out.extend_from_slice(CACHE_MAGIC);
        out.extend_from_slice(&CACHE_FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&digest);
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    /// Deserializes and validates a bundle previously created with [`Self::to_cache_bytes`].
    pub fn from_cache_bytes(bytes: &[u8]) -> Result<Self, YaraBundleCacheError> {
        if bytes.len() < CACHE_HEADER_LEN || &bytes[..CACHE_MAGIC.len()] != CACHE_MAGIC {
            return Err(YaraBundleCacheError::InvalidHeader);
        }
        let version_start = CACHE_MAGIC.len();
        let version = u32::from_le_bytes(
            bytes[version_start..version_start + size_of::<u32>()]
                .try_into()
                .map_err(|_| YaraBundleCacheError::InvalidHeader)?,
        );
        if version != CACHE_FORMAT_VERSION {
            return Err(YaraBundleCacheError::UnsupportedVersion {
                expected: CACHE_FORMAT_VERSION,
                actual: version,
            });
        }
        let digest_start = version_start + size_of::<u32>();
        let expected_digest = &bytes[digest_start..CACHE_HEADER_LEN];
        let compressed = &bytes[CACHE_HEADER_LEN..];
        if sha256(compressed).as_slice() != expected_digest {
            return Err(YaraBundleCacheError::ChecksumMismatch);
        }

        let decoder = zstd::stream::read::Decoder::new(compressed).map_err(YaraBundleCacheError::Compression)?;
        let mut raw = Vec::new();
        decoder
            .take((MAX_CACHE_UNCOMPRESSED_BYTES + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(YaraBundleCacheError::Compression)?;
        if raw.len() > MAX_CACHE_UNCOMPRESSED_BYTES {
            return Err(YaraBundleCacheError::PayloadTooLarge);
        }
        if raw.len() < 4 {
            return Err(YaraBundleCacheError::InvalidHeader);
        }

        let meta_len = u32::from_le_bytes(raw[..4].try_into().map_err(|_| YaraBundleCacheError::InvalidHeader)?) as usize;
        let meta_end = 4usize.checked_add(meta_len).ok_or(YaraBundleCacheError::InvalidHeader)?;
        if meta_end > raw.len() {
            return Err(YaraBundleCacheError::InvalidHeader);
        }
        let meta: SerializedBundleMeta = serde_json::from_slice(&raw[4..meta_end]).map_err(YaraBundleCacheError::Metadata)?;
        let rules = Rules::deserialize(&raw[meta_end..]).map_err(YaraBundleCacheError::Rules)?;

        Ok(Self {
            rules: Some(rules),
            namespace_to_path: meta.namespace_to_path,
            diagnostics: meta.diagnostics,
            compiled_file_count: meta.compiled_file_count,
            skipped_file_count: meta.skipped_file_count,
        })
    }
}

fn configure_compiler(options: &YaraCompileOptions, include_dirs: &[PathBuf]) -> Compiler<'static> {
    let mut compiler = Compiler::new();
    compiler.relaxed_re_syntax(options.relaxed_re_syntax);
    compiler.enable_includes(options.allow_includes);
    if options.allow_includes {
        for dir in include_dirs {
            compiler.add_include_dir(dir);
        }
    }
    if options.inject_file_ext_vars {
        let _ = compiler.define_global("filename", "");
        let _ = compiler.define_global("filepath", "");
        let _ = compiler.define_global("extension", "");
    }
    compiler
}

fn collect_include_dirs(sources: &[YaraSourceInput]) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut dirs = Vec::new();
    for src in sources {
        if let Some(parent) = src.path.parent().filter(|p| !p.as_os_str().is_empty())
            && seen.insert(parent.to_path_buf())
        {
            dirs.push(parent.to_path_buf());
        }
    }
    dirs
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

fn collect_compiler_warnings(compiler: &Compiler<'_>, fallback_path: &Path, out: &mut Vec<YaraCompileDiagnostic>) {
    for warning in compiler.warnings() {
        out.push(YaraCompileDiagnostic {
            path: fallback_path.to_path_buf(),
            severity: YaraDiagnosticSeverity::Warning,
            message: warning.to_string(),
        });
    }
}

/// Compiles `sources` into a [`CompiledYaraBundle`] with per-file namespace isolation and partial-compile resilience.
///
/// Fast path compiles all sources in a single `yara_x::Compiler` pass. If any source fails to compile,
/// each source is validated individually so broken files are skipped with diagnostics while valid rules
/// continue to compile and scan normally.
pub fn compile_sources(sources: &[YaraSourceInput], options: &YaraCompileOptions, cancel: Option<&AtomicBool>) -> CompiledYaraBundle {
    let mut namespace_to_path = HashMap::with_capacity(sources.len());
    for src in sources {
        namespace_to_path.insert(src.namespace.clone(), src.path.clone());
    }

    if sources.is_empty() || is_cancelled(cancel) {
        return CompiledYaraBundle {
            rules: None,
            namespace_to_path,
            diagnostics: Vec::new(),
            compiled_file_count: 0,
            skipped_file_count: 0,
        };
    }

    let include_dirs = if options.allow_includes { collect_include_dirs(sources) } else { Vec::new() };

    // Fast path: compile every source in a single compiler invocation.
    let mut batch = configure_compiler(options, &include_dirs);
    let mut batch_had_error = false;
    for src in sources {
        if is_cancelled(cancel) {
            return CompiledYaraBundle {
                rules: None,
                namespace_to_path,
                diagnostics: Vec::new(),
                compiled_file_count: 0,
                skipped_file_count: 0,
            };
        }
        batch.new_namespace(&src.namespace);
        let code = SourceCode::from(src.content.as_str()).with_origin(src.path.to_string_lossy().into_owned());
        if batch.add_source(code).is_err() {
            batch_had_error = true;
            break;
        }
    }

    if !batch_had_error {
        let mut diagnostics = Vec::new();
        for warning in batch.warnings() {
            diagnostics.push(YaraCompileDiagnostic {
                path: sources[0].path.clone(),
                severity: YaraDiagnosticSeverity::Warning,
                message: warning.to_string(),
            });
        }
        let rules = batch.build();
        return CompiledYaraBundle {
            rules: Some(rules),
            namespace_to_path,
            diagnostics,
            compiled_file_count: sources.len(),
            skipped_file_count: 0,
        };
    }

    // Fallback path: validate each source individually to isolate failing files.
    let mut diagnostics = Vec::new();
    let mut valid_sources: Vec<&YaraSourceInput> = Vec::with_capacity(sources.len());
    let mut skipped_file_count = 0usize;

    for src in sources {
        if is_cancelled(cancel) {
            return CompiledYaraBundle {
                rules: None,
                namespace_to_path,
                diagnostics,
                compiled_file_count: 0,
                skipped_file_count,
            };
        }
        let single_include_dirs = if options.allow_includes {
            src.path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| vec![p.to_path_buf()])
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut single = configure_compiler(options, &single_include_dirs);
        single.new_namespace(&src.namespace);
        let code = SourceCode::from(src.content.as_str()).with_origin(src.path.to_string_lossy().into_owned());
        match single.add_source(code) {
            Ok(_) => {
                collect_compiler_warnings(&single, &src.path, &mut diagnostics);
                valid_sources.push(src);
            }
            Err(first_err) => {
                skipped_file_count += 1;
                let errors = single.errors();
                if errors.is_empty() {
                    diagnostics.push(YaraCompileDiagnostic {
                        path: src.path.clone(),
                        severity: YaraDiagnosticSeverity::Error,
                        message: first_err.to_string(),
                    });
                } else {
                    for err in errors {
                        diagnostics.push(YaraCompileDiagnostic {
                            path: src.path.clone(),
                            severity: YaraDiagnosticSeverity::Error,
                            message: err.to_string(),
                        });
                    }
                }
            }
        }
    }

    if valid_sources.is_empty() || is_cancelled(cancel) {
        return CompiledYaraBundle {
            rules: None,
            namespace_to_path,
            diagnostics,
            compiled_file_count: 0,
            skipped_file_count,
        };
    }

    let mut final_compiler = configure_compiler(options, &include_dirs);
    let mut compiled_file_count = 0usize;
    for src in valid_sources {
        if is_cancelled(cancel) {
            return CompiledYaraBundle {
                rules: None,
                namespace_to_path,
                diagnostics,
                compiled_file_count: 0,
                skipped_file_count,
            };
        }
        final_compiler.new_namespace(&src.namespace);
        let code = SourceCode::from(src.content.as_str()).with_origin(src.path.to_string_lossy().into_owned());
        if final_compiler.add_source(code).is_ok() {
            compiled_file_count += 1;
        } else {
            skipped_file_count += 1;
            for err in final_compiler.errors() {
                diagnostics.push(YaraCompileDiagnostic {
                    path: src.path.clone(),
                    severity: YaraDiagnosticSeverity::Error,
                    message: err.to_string(),
                });
            }
        }
    }

    let rules = if compiled_file_count > 0 { Some(final_compiler.build()) } else { None };

    CompiledYaraBundle {
        rules,
        namespace_to_path,
        diagnostics,
        compiled_file_count,
        skipped_file_count,
    }
}

/// Scans `data` with a compiled [`CompiledYaraBundle`], offsetting all recorded matches by `base_offset`.
pub fn scan_compiled(
    bundle: &CompiledYaraBundle,
    data: &[u8],
    base_offset: usize,
    timeout_secs: u64,
    max_matches_per_pattern: usize,
    ext_vars: Option<&YaraExternalVars>,
    cancel: Option<&AtomicBool>,
) -> YaraScanResult {
    if is_cancelled(cancel) {
        return YaraScanResult {
            cancelled: true,
            diagnostics: bundle.diagnostics.clone(),
            compiled_file_count: bundle.compiled_file_count,
            skipped_file_count: bundle.skipped_file_count,
            ..Default::default()
        };
    }

    let Some(rules) = &bundle.rules else {
        return YaraScanResult {
            diagnostics: bundle.diagnostics.clone(),
            compiled_file_count: bundle.compiled_file_count,
            skipped_file_count: bundle.skipped_file_count,
            ..Default::default()
        };
    };

    let started = Instant::now();
    let effective_max_matches = if max_matches_per_pattern == 0 { usize::MAX } else { max_matches_per_pattern };
    let mut scanner = Scanner::new(rules);
    if timeout_secs > 0 {
        scanner.set_timeout(Duration::from_secs(timeout_secs));
    }
    scanner.max_matches_per_pattern(effective_max_matches);

    if let Some(vars) = ext_vars {
        let _ = scanner.set_global("filename", vars.filename.as_str());
        let _ = scanner.set_global("filepath", vars.filepath.as_str());
        let _ = scanner.set_global("extension", vars.extension.as_str());
    }

    let scan_outcome = scanner.scan(data);
    let elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;

    if is_cancelled(cancel) {
        return YaraScanResult {
            cancelled: true,
            elapsed_ms,
            diagnostics: bundle.diagnostics.clone(),
            compiled_file_count: bundle.compiled_file_count,
            skipped_file_count: bundle.skipped_file_count,
            ..Default::default()
        };
    }

    match scan_outcome {
        Ok(results) => {
            let mut matched_rules = Vec::new();
            for rule in results.matching_rules() {
                let namespace = rule.namespace().to_string();
                let source_path = bundle.source_path_for_namespace(&namespace).cloned();
                let tags = rule.tags().map(|tag| tag.identifier().to_string()).collect();
                let metadata = rule.metadata().map(|(key, val)| (key.to_string(), convert_meta_value(val))).collect();

                let mut patterns = Vec::new();
                for pattern in rule.patterns() {
                    let mut spans = Vec::new();
                    for m in pattern.matches() {
                        let range = m.range();
                        spans.push(YaraMatchSpan {
                            offset: base_offset.saturating_add(range.start),
                            len: range.len(),
                            preview: format_match_preview(m.data(), DEFAULT_MATCH_PREVIEW_MAX_CHARS),
                        });
                    }
                    if !spans.is_empty() {
                        let truncated = max_matches_per_pattern > 0 && spans.len() >= max_matches_per_pattern;
                        patterns.push(YaraPatternMatch {
                            identifier: pattern.identifier().to_string(),
                            matches: spans,
                            truncated,
                        });
                    }
                }

                matched_rules.push(YaraRuleMatch {
                    identifier: rule.identifier().to_string(),
                    namespace,
                    source_path,
                    tags,
                    metadata,
                    patterns,
                });
            }

            YaraScanResult {
                rules: matched_rules,
                diagnostics: bundle.diagnostics.clone(),
                compiled_file_count: bundle.compiled_file_count,
                skipped_file_count: bundle.skipped_file_count,
                elapsed_ms,
                timed_out: false,
                cancelled: false,
            }
        }
        Err(ScanError::Timeout) => YaraScanResult {
            diagnostics: bundle.diagnostics.clone(),
            compiled_file_count: bundle.compiled_file_count,
            skipped_file_count: bundle.skipped_file_count,
            elapsed_ms,
            timed_out: true,
            cancelled: false,
            ..Default::default()
        },
        Err(err) => {
            let mut diagnostics = bundle.diagnostics.clone();
            diagnostics.push(YaraCompileDiagnostic {
                path: PathBuf::new(),
                severity: YaraDiagnosticSeverity::Error,
                message: err.to_string(),
            });
            YaraScanResult {
                diagnostics,
                compiled_file_count: bundle.compiled_file_count,
                skipped_file_count: bundle.skipped_file_count,
                elapsed_ms,
                timed_out: false,
                cancelled: false,
                ..Default::default()
            }
        }
    }
}

fn convert_meta_value(value: MetaValue<'_>) -> YaraMetaValue {
    match value {
        MetaValue::Integer(v) => YaraMetaValue::Integer(v),
        MetaValue::Float(v) => YaraMetaValue::Float(v),
        MetaValue::Bool(v) => YaraMetaValue::Bool(v),
        MetaValue::String(s) => YaraMetaValue::String(s.to_string()),
        MetaValue::Bytes(b) => YaraMetaValue::Bytes(b.to_vec()),
    }
}
