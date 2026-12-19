use crate::core::buffer::Buffer;
use crate::core::editor::Editor;
use crate::core::structure::protobuf::decoder::{ProtobufParseConfig, decode_protobuf_buffer};
use crate::core::structure::protobuf::schema::ProtoSchema;
use crate::core::structure::types::ParseProgress;
use crate::core::structure::{KaitaiInterpreter, KaitaiStream, KsyDefinition, ParseResult, ParsedField};
use gpui_kit::{App, BackgroundExecutor, Entity};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Internal update queue item representing pending parsing fields and progress.
pub(crate) struct PendingParseUpdate {
    pub(crate) definition_id: String,
    pub(crate) fields: VecDeque<Arc<[ParsedField]>>,
    pub(crate) parsed_offset: usize,
    pub(crate) total_bytes: usize,
    pub(crate) is_done: bool,
    pub(crate) is_finalizing: bool,
    pub(crate) parse_result: Option<Arc<ParseResult>>,
}

/// A batch of fields extracted from the mailbox for incremental UI updates.
pub(crate) struct ParseUpdateBatch {
    pub(crate) definition_id: String,
    pub(crate) fields: Vec<Arc<[ParsedField]>>,
    pub(crate) parsed_offset: usize,
    pub(crate) total_bytes: usize,
    pub(crate) is_done: bool,
    pub(crate) is_finalizing: bool,
    pub(crate) parse_result: Option<Arc<ParseResult>>,
    pub(crate) has_more_fields: bool,
}

impl ParseUpdateBatch {
    pub(crate) fn discard_on_background(self, executor: &BackgroundExecutor) {
        executor
            .spawn(async move {
                drop(self);
            })
            .detach();
    }
}

/// Outcome of attempting to deliver a parse update batch to an editor view.
pub(crate) enum ParseUpdateDelivery {
    Applied {
        should_continue: bool,
        has_more_fields: bool,
        changed_path: Option<std::path::PathBuf>,
    },
    Stale(ParseUpdateBatch),
}

/// Thread-safe queue buffering parse updates from the background parser thread
/// and coalescing them for smooth foreground UI delivery.
pub(crate) struct ParseUpdateMailbox {
    pending: Mutex<Option<PendingParseUpdate>>,
    notify: tokio::sync::Notify,
    closed: AtomicBool,
}

impl ParseUpdateMailbox {
    pub(crate) fn new() -> Self {
        Self {
            pending: Mutex::new(None),
            notify: tokio::sync::Notify::new(),
            closed: AtomicBool::new(false),
        }
    }

    pub(crate) fn publish(&self, progress: ParseProgress) {
        let discarded = self.enqueue(progress);
        crate::core::dealloc::discard_in_background(discarded);
    }

    /// Stores `progress` in the pending slot and returns the queued field chunks
    /// that were superseded, so the caller can drop them after the lock is released.
    fn enqueue(&self, progress: ParseProgress) -> Vec<Arc<[ParsedField]>> {
        if self.closed.load(Ordering::Acquire) {
            return Vec::new();
        }

        let mut pending = self.pending.lock().expect("parse update mailbox lock");
        if self.closed.load(Ordering::Acquire) {
            return Vec::new();
        }
        let update = pending.get_or_insert_with(|| PendingParseUpdate {
            definition_id: progress.definition_id.clone(),
            fields: VecDeque::new(),
            parsed_offset: progress.parsed_offset,
            total_bytes: progress.total_bytes,
            is_done: false,
            is_finalizing: false,
            parse_result: None,
        });

        update.definition_id = progress.definition_id;
        update.parsed_offset = progress.parsed_offset;
        update.total_bytes = progress.total_bytes;
        update.is_done = progress.is_done;
        update.is_finalizing = progress.is_finalizing;
        if !progress.fields.is_empty() {
            update.fields.push_back(progress.fields);
        }
        let mut discarded = Vec::new();
        if progress.parse_result.is_some() {
            update.parse_result = progress.parse_result;
            // The final result contains every field. Discarding queued partial
            // chunks prevents stale intermediate work from delaying completion.
            // The chunks are handed back so their (potentially huge) drop runs
            // after the mailbox lock is released.
            discarded = std::mem::take(&mut update.fields).into_iter().collect();
        }

        drop(pending);
        self.notify.notify_one();
        discarded
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify.notify_one();
    }

    pub(crate) fn close_and_discard(&self, executor: &BackgroundExecutor) {
        self.closed.store(true, Ordering::Release);
        let pending = self.pending.lock().expect("parse update mailbox lock").take();
        if let Some(pending) = pending {
            executor
                .spawn(async move {
                    drop(pending);
                })
                .detach();
        }
        self.notify.notify_one();
    }

    pub(crate) fn take_batch(&self, max_fields: usize) -> Option<ParseUpdateBatch> {
        let mut pending = self.pending.lock().expect("parse update mailbox lock");
        let update = pending.as_mut()?;

        if update.parse_result.is_some() {
            let update = pending.take().expect("pending parse update");
            return Some(ParseUpdateBatch {
                definition_id: update.definition_id,
                fields: Vec::new(),
                parsed_offset: update.parsed_offset,
                total_bytes: update.total_bytes,
                is_done: update.is_done,
                is_finalizing: update.is_finalizing,
                parse_result: update.parse_result,
                has_more_fields: false,
            });
        }

        let mut fields = Vec::new();
        let mut field_count = 0;
        while let Some(chunk) = update.fields.front()
            && (fields.is_empty() || field_count + chunk.len() <= max_fields)
        {
            let chunk = update.fields.pop_front().expect("parse field chunk");
            field_count += chunk.len();
            fields.push(chunk);
        }

        let has_more_fields = !update.fields.is_empty();
        let batch = ParseUpdateBatch {
            definition_id: update.definition_id.clone(),
            fields,
            parsed_offset: update.parsed_offset,
            total_bytes: update.total_bytes,
            is_done: update.is_done,
            is_finalizing: update.is_finalizing,
            parse_result: None,
            has_more_fields,
        };

        if !has_more_fields {
            pending.take();
        }
        Some(batch)
    }
}

/// Errors returned while loading a `.ksy` structure definition from disk.
pub enum KsyLoadError {
    Read(std::io::Error),
    Parse(serde_yaml::Error),
}

fn find_disk_import_file(base_dir: &std::path::Path, import_key: &str) -> Option<std::path::PathBuf> {
    if let Some(rel_abs) = import_key.strip_prefix('/') {
        let rel_file = format!("{rel_abs}.ksy");
        for anc in base_dir.ancestors() {
            let direct = anc.join(&rel_file);
            if direct.is_file() {
                return Some(direct);
            }
            let ks_path = anc.join("ks_path").join(&rel_file);
            if ks_path.is_file() {
                return Some(ks_path);
            }
        }
        None
    } else {
        let candidate = base_dir.join(format!("{import_key}.ksy"));
        candidate.is_file().then_some(candidate)
    }
}

/// Errors returned while resolving `.ksy` disk imports.
#[derive(Debug)]
#[allow(dead_code)]
pub enum KsyImportError {
    ImportNotFound { import_key: String, base_dir: std::path::PathBuf },
    Read { path: std::path::PathBuf, source: std::io::Error },
    Parse { path: std::path::PathBuf, source: serde_yaml::Error },
}

impl std::fmt::Display for KsyImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ImportNotFound { import_key, base_dir } => {
                write!(f, "import '{import_key}' was not found (searched from {})", base_dir.display())
            }
            Self::Read { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::Parse { path, source } => write!(f, "failed to parse {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for KsyImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Parse { source, .. } => Some(source),
            Self::ImportNotFound { .. } => None,
        }
    }
}

fn resolve_ksy_disk_imports(ksy: &mut KsyDefinition, root_path: &std::path::Path) -> Result<(), KsyImportError> {
    let base_dir = root_path.parent().unwrap_or_else(|| std::path::Path::new("."));
    ksy.resolve_imports_with(|import_key| {
        let target = find_disk_import_file(base_dir, import_key).ok_or_else(|| KsyImportError::ImportNotFound {
            import_key: import_key.to_string(),
            base_dir: base_dir.to_path_buf(),
        })?;
        let text = std::fs::read_to_string(&target).map_err(|source| KsyImportError::Read { path: target.clone(), source })?;
        serde_yaml::from_str::<KsyDefinition>(&text).map_err(|source| KsyImportError::Parse { path: target, source })
    })
}

/// Loads a `.ksy` file from `path` and strictly resolves all declared `meta.imports`.
#[allow(dead_code)]
pub fn load_ksy_from_path_with_imports(path: &std::path::Path) -> Result<KsyDefinition, KsyImportError> {
    let contents = std::fs::read_to_string(path).map_err(|source| KsyImportError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let mut ksy = serde_yaml::from_str::<KsyDefinition>(&contents).map_err(|source| KsyImportError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    resolve_ksy_disk_imports(&mut ksy, path)?;
    Ok(ksy)
}

/// A `.ksy` definition loaded for UI presentation.
pub struct LoadedKsy {
    pub ksy: KsyDefinition,
    /// Set when companion `meta.imports` could not be fully resolved from disk.
    /// The definition is still usable, but types from the failed import are unavailable.
    pub import_warning: Option<KsyImportError>,
}

/// Loads a `.ksy` file for UI presentation, resolving companion imports on disk best-effort.
pub fn load_ksy_for_ui(path: &std::path::Path) -> Result<LoadedKsy, KsyLoadError> {
    let contents = std::fs::read_to_string(path).map_err(KsyLoadError::Read)?;
    let mut ksy = serde_yaml::from_str::<KsyDefinition>(&contents).map_err(KsyLoadError::Parse)?;
    let import_warning = resolve_ksy_disk_imports(&mut ksy, path).err();
    Ok(LoadedKsy { ksy, import_warning })
}

/// Errors returned while loading a `.proto` structure definition from disk.
#[derive(Debug)]
pub enum ProtoLoadError {
    Read(std::io::Error),
    Schema(crate::core::structure::protobuf::schema::ProtoSchemaError),
}

impl std::fmt::Display for ProtoLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ProtoLoadError {}

fn find_proto_disk_import(base_dir: &std::path::Path, import_key: &str) -> Option<std::path::PathBuf> {
    let rel = import_key.trim_start_matches('/');
    for anc in base_dir.ancestors() {
        let candidate = anc.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Loads a `.proto` schema from `path`, resolving companion disk imports relative to `path` and ancestors
/// and falling back to built-in Well-Known Types when not present on disk.
pub fn load_proto_for_ui(path: &std::path::Path) -> Result<ProtoSchema, ProtoLoadError> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let contents = std::fs::read_to_string(&canonical).map_err(ProtoLoadError::Read)?;
    let base_dir = canonical.parent().unwrap_or_else(|| std::path::Path::new("."));
    let source_name = canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical.display().to_string());

    ProtoSchema::from_source_with_imports(source_name, &contents, |import_key| {
        let Some(target) = find_proto_disk_import(base_dir, import_key) else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(&target).map_err(|e| crate::core::structure::protobuf::schema::ProtoSchemaError::ImportReadFailed {
            path: target.display().to_string(),
            detail: e.to_string(),
        })?;
        Ok(Some(text))
    })
    .map_err(ProtoLoadError::Schema)
}

/// Service managing asynchronous structure parsing, progress streaming,
/// and background object lifecycle management.
#[derive(Debug, Clone, Default)]
pub struct StructureService;

impl StructureService {
    /// Creates a new `StructureService`.
    pub fn new() -> Self {
        Self
    }

    /// Initiates asynchronous structure parsing for the given editor entity,
    /// managing cancellation, incremental UI delivery batches, and error reporting.
    pub fn start_parse(&self, editor_entity: &Entity<Editor>, ksy: Arc<KsyDefinition>, cx: &mut App) {
        let cancel_token = Arc::new(AtomicBool::new(false));
        let cancel_token_clone = cancel_token.clone();

        let (doc_arc, doc_path, generation) = editor_entity.update(cx, |editor, cx| {
            let (total, path) = {
                let doc = editor.document.read().expect("document read lock");
                (doc.buffer().len(), doc.path().to_path_buf())
            };
            editor.structure.start_async_parse(total, cancel_token.clone());
            editor.set_ksy_definition(ksy.clone());
            editor.begin_partial_parse_result(ksy.meta.id.clone());
            editor.invalidate_line_map();
            cx.notify();
            (editor.document.clone(), Some(path), editor.structure.generation)
        });

        if let Some(ref path) = doc_path {
            let service = crate::app_state::AppState::global(cx).document_service.clone();
            service.notify_document_changed(path, cx);
        }

        let mailbox = Arc::new(ParseUpdateMailbox::new());
        let producer_mailbox = mailbox.clone();

        let buffer = doc_arc.read().map(|doc| doc.buffer().clone()).unwrap_or_else(|_| Buffer::empty());

        let progress_mailbox = producer_mailbox.clone();
        cx.background_executor()
            .spawn(async move {
                run_parse_job(
                    move || {
                        let mut stream = KaitaiStream::new(buffer.data());
                        let interpreter = KaitaiInterpreter::new((*ksy).clone());
                        let token_for_closure = cancel_token_clone.clone();
                        interpreter.parse_with_progress_cancellable(&mut stream, Some(&cancel_token_clone), move |progress| {
                            if !token_for_closure.load(Ordering::Relaxed) {
                                progress_mailbox.publish(progress.clone());
                            }
                        });
                    },
                    &producer_mailbox,
                );
            })
            .detach();

        // Hold only a weak handle: a strong `Entity<Editor>` here would keep a closed
        // tab's editor (and its buffer) alive until the parse finishes.
        let editor_entity = editor_entity.downgrade();
        cx.spawn(async move |cx| {
            const MAX_FIELDS_PER_UPDATE: usize = 1024;
            let mut completed_or_stale = false;

            loop {
                let notified = mailbox.notify.notified();
                let Some(batch) = mailbox.take_batch(MAX_FIELDS_PER_UPDATE) else {
                    if mailbox.closed.load(Ordering::Acquire) {
                        break;
                    }
                    notified.await;
                    continue;
                };

                let mut batch = Some(batch);
                let delivery = editor_entity.update(cx, |editor, cx| {
                    let batch = batch.take().expect("parse update batch must be present");
                    let delivery = apply_parse_update_batch(editor, generation, batch);
                    if matches!(delivery, ParseUpdateDelivery::Applied { .. }) {
                        cx.notify();
                    }
                    delivery
                });

                let (should_continue, has_more_fields, changed_path) = match delivery {
                    Ok(ParseUpdateDelivery::Applied {
                        should_continue,
                        has_more_fields,
                        changed_path,
                    }) => (should_continue, has_more_fields, changed_path),
                    Ok(ParseUpdateDelivery::Stale(stale_batch)) => {
                        completed_or_stale = true;
                        let executor = cx.background_executor();
                        mailbox.close_and_discard(executor);
                        stale_batch.discard_on_background(executor);
                        break;
                    }
                    Err(_) => {
                        // The editor was closed; its structure state already cancelled the parser.
                        completed_or_stale = true;
                        let executor = cx.background_executor();
                        mailbox.close_and_discard(executor);
                        if let Some(unapplied) = batch.take() {
                            unapplied.discard_on_background(executor);
                        }
                        break;
                    }
                };

                if let Some(path) = changed_path {
                    cx.update(|cx| {
                        let service = crate::app_state::AppState::global(cx).document_service.clone();
                        service.notify_document_changed(&path, cx);
                    });
                }

                if !should_continue {
                    completed_or_stale = true;
                    break;
                }

                if has_more_fields || should_continue {
                    cx.background_executor().timer(std::time::Duration::from_millis(16)).await;
                }
            }

            if !completed_or_stale {
                // `Err` means the editor is already gone, so there is no state to finalize.
                let _ = editor_entity.update(cx, |editor, cx| {
                    if finalize_aborted_parse(editor, generation) {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Initiates asynchronous Protocol Buffers decoding for `editor_entity` without wiping
    /// the previous parse result prematurely, ensuring smooth updates on type overrides.
    pub fn start_protobuf_parse(&self, editor_entity: &Entity<Editor>, config: Arc<ProtobufParseConfig>, cx: &mut App) {
        let cancel_token = Arc::new(AtomicBool::new(false));
        let cancel_token_clone = cancel_token.clone();

        let (doc_arc, doc_path, generation) = editor_entity.update(cx, |editor, cx| {
            let (total, path) = {
                let doc = editor.document.read().expect("document read lock");
                (doc.buffer().len(), doc.path().to_path_buf())
            };
            editor.structure.start_async_parse(total, cancel_token.clone());
            editor.set_protobuf_config(config.clone());
            editor.invalidate_line_map();
            cx.notify();
            (editor.document.clone(), Some(path), editor.structure.generation)
        });

        if let Some(ref path) = doc_path {
            let service = crate::app_state::AppState::global(cx).document_service.clone();
            service.notify_document_changed(path, cx);
        }

        let buffer = doc_arc.read().map(|doc| doc.buffer().clone()).unwrap_or_else(|_| Buffer::empty());
        let editor_entity = editor_entity.downgrade();
        let parse_task = cx.background_executor().spawn(async move {
            let total_size = buffer.len();
            let result = decode_protobuf_buffer(buffer.data(), &config, Some(&cancel_token_clone));
            if cancel_token_clone.load(Ordering::Relaxed) {
                return None;
            }
            Some(Arc::new(result.with_structure_line_map(total_size)))
        });

        cx.spawn(async move |cx| {
            let Some(res) = parse_task.await else {
                return;
            };
            // `Err` means the editor was closed while parsing; nothing to apply.
            let changed_path = editor_entity
                .update(cx, |editor, cx| {
                    if editor.structure.generation != generation || cancel_token.load(Ordering::Relaxed) {
                        return None;
                    }
                    editor.set_parse_result_arc(res);
                    editor.structure.finish_parse();
                    editor.structure.cancel_token = None;
                    cx.notify();
                    editor.document.read().ok().map(|doc| doc.path().to_path_buf())
                })
                .ok()
                .flatten();

            if let Some(path) = changed_path {
                cx.update(|cx| {
                    let service = crate::app_state::AppState::global(cx).document_service.clone();
                    service.notify_document_changed(&path, cx);
                });
            }
        })
        .detach();
    }
}

struct MailboxCloseGuard<'a>(&'a ParseUpdateMailbox);

impl Drop for MailboxCloseGuard<'_> {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Executes a structure parsing job while guaranteeing `mailbox.close()` runs
/// even if the parser panics, preventing the foreground consumer from hanging.
fn run_parse_job(work: impl FnOnce(), mailbox: &ParseUpdateMailbox) {
    let _close_guard = MailboxCloseGuard(mailbox);
    if let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
        let detail = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown panic payload");
        eprintln!("Structure parser panicked: {detail}");
    }
}

/// Applies a single parse update batch to `editor`, returning whether the consumer
/// should continue and whether sibling editors sharing the document must be notified.
fn apply_parse_update_batch(editor: &mut Editor, generation: usize, batch: ParseUpdateBatch) -> ParseUpdateDelivery {
    if editor.structure.generation != generation {
        return ParseUpdateDelivery::Stale(batch);
    }
    if !editor.structure.is_parse_in_progress() && !batch.is_done {
        return ParseUpdateDelivery::Stale(batch);
    }
    let is_done = batch.is_done;
    let has_more_fields = batch.has_more_fields;
    editor.structure.progress_offset = batch.parsed_offset;
    editor.structure.total_size = batch.total_bytes;
    if batch.is_finalizing {
        editor.structure.set_finalizing();
    } else if editor.structure.is_finalizing() {
        editor.structure.set_parsing();
    }
    let mut document_updated = false;
    if let Some(res) = batch.parse_result {
        editor.set_parse_result_arc(res);
        document_updated = true;
    } else if batch.fields.iter().any(|chunk| !chunk.is_empty()) {
        editor.append_parse_chunks(batch.definition_id, batch.fields, batch.parsed_offset, batch.total_bytes);
        document_updated = true;
    }
    if is_done {
        editor.structure.finish_parse();
        editor.structure.cancel_token = None;
    }
    let changed_path = if document_updated || is_done {
        editor.document.read().ok().map(|doc| doc.path().to_path_buf())
    } else {
        None
    };
    ParseUpdateDelivery::Applied {
        should_continue: !is_done,
        has_more_fields,
        changed_path,
    }
}

/// Clears in-progress parsing state if the mailbox closed abnormally without
/// delivering a final `is_done` batch for the active generation.
fn finalize_aborted_parse(editor: &mut Editor, generation: usize) -> bool {
    if editor.structure.generation != generation || !editor.structure.is_parse_in_progress() {
        return false;
    }
    editor.structure.finish_parse();
    editor.structure.cancel_token = None;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_parse_update_batch_reports_changed_path_for_document_updates_and_completion() {
        let doc_path = std::path::PathBuf::from("shared_firmware.bin");
        let doc = Arc::new(std::sync::RwLock::new(crate::core::document::Document::new(
            doc_path.clone(),
            Buffer::new(vec![0x01, 0x02, 0x03, 0x04]),
        )));
        let mut editor = Editor::new(doc);
        editor.structure.start_async_parse(4, Arc::new(AtomicBool::new(false)));
        let active_gen = editor.structure.generation;

        // 1. Progress-only batch (no fields, no parse_result, not done) does not mutate shared Document metadata.
        let progress_only = apply_parse_update_batch(
            &mut editor,
            active_gen,
            ParseUpdateBatch {
                definition_id: "demo".into(),
                fields: Vec::new(),
                parsed_offset: 2,
                total_bytes: 4,
                is_done: false,
                is_finalizing: false,
                parse_result: None,
                has_more_fields: false,
            },
        );
        assert!(matches!(
            progress_only,
            ParseUpdateDelivery::Applied {
                should_continue: true,
                has_more_fields: false,
                changed_path: None,
            }
        ));

        // 2. Partial chunk batch updates shared Document::metadata.parse_result -> must notify sibling editors.
        let sample_field = ParsedField {
            id: "magic".into(),
            field_type: "u1".into(),
            offset: 0,
            size: 1,
            value: crate::core::structure::FieldValue::U8(1),
            color: crate::core::color::RgbaColor::new(0, 0, 0, 255),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        };
        let partial = apply_parse_update_batch(
            &mut editor,
            active_gen,
            ParseUpdateBatch {
                definition_id: "demo".into(),
                fields: vec![Arc::from(vec![sample_field].into_boxed_slice())],
                parsed_offset: 1,
                total_bytes: 4,
                is_done: false,
                is_finalizing: false,
                parse_result: None,
                has_more_fields: true,
            },
        );
        match partial {
            ParseUpdateDelivery::Applied {
                should_continue,
                has_more_fields,
                changed_path,
            } => {
                assert!(should_continue);
                assert!(has_more_fields);
                assert_eq!(changed_path.as_deref(), Some(doc_path.as_path()));
            }
            ParseUpdateDelivery::Stale(_) => panic!("expected Applied delivery for partial chunks"),
        }

        // 3. Final completion batch sets final ParseResult and finishes parse -> must notify sibling editors.
        let final_res = Arc::new(ParseResult::empty("demo".into()));
        let done = apply_parse_update_batch(
            &mut editor,
            active_gen,
            ParseUpdateBatch {
                definition_id: "demo".into(),
                fields: Vec::new(),
                parsed_offset: 4,
                total_bytes: 4,
                is_done: true,
                is_finalizing: false,
                parse_result: Some(final_res),
                has_more_fields: false,
            },
        );
        match done {
            ParseUpdateDelivery::Applied {
                should_continue,
                has_more_fields,
                changed_path,
            } => {
                assert!(!should_continue);
                assert!(!has_more_fields);
                assert_eq!(changed_path.as_deref(), Some(doc_path.as_path()));
                assert!(!editor.structure.is_parse_in_progress());
            }
            ParseUpdateDelivery::Stale(_) => panic!("expected Applied delivery for completion batch"),
        }
    }

    #[test]
    fn test_run_parse_job_closes_mailbox_and_notifies_on_panic() {
        let mailbox = Arc::new(ParseUpdateMailbox::new());
        let notified = mailbox.notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        run_parse_job(|| panic!("simulated parser panic"), &mailbox);

        assert!(mailbox.closed.load(Ordering::Acquire), "mailbox must be closed even when the parser job panics");
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(
            std::future::Future::poll(notified, &mut cx).is_ready(),
            "mailbox waiter must be woken on parser panic"
        );
    }

    #[test]
    fn test_finalize_aborted_parse_clears_in_progress_state_for_matching_generation_only() {
        let doc = Arc::new(std::sync::RwLock::new(crate::core::document::Document::new(
            std::path::PathBuf::from("test.bin"),
            Buffer::new(vec![0x01, 0x02, 0x03]),
        )));
        let mut editor = Editor::new(doc);
        let token = Arc::new(AtomicBool::new(false));
        editor.structure.start_async_parse(3, token);
        let active_gen = editor.structure.generation;
        assert!(editor.structure.is_parse_in_progress());

        // Stale generation must not disturb the active parse.
        assert!(!finalize_aborted_parse(&mut editor, active_gen.wrapping_sub(1)));
        assert!(editor.structure.is_parse_in_progress());
        assert!(editor.structure.cancel_token.is_some());

        // Matching generation must clear the stuck Parsing state and cancel token.
        assert!(finalize_aborted_parse(&mut editor, active_gen));
        assert!(!editor.structure.is_parse_in_progress());
        assert!(editor.structure.cancel_token.is_none());

        // Already-idle editor is a no-op.
        assert!(!finalize_aborted_parse(&mut editor, active_gen));
    }

    #[test]
    fn test_parse_update_mailbox_batching_and_coalescing() {
        let mailbox = ParseUpdateMailbox::new();

        // 1. Initial empty mailbox
        assert!(mailbox.take_batch(100).is_none());

        // 2. Publish progress with some fields
        let progress = ParseProgress {
            definition_id: "test_def".into(),
            fields: Arc::from(vec![].into_boxed_slice()),
            parsed_offset: 50,
            total_bytes: 100,
            is_done: false,
            is_finalizing: false,
            errors: Vec::new(),
            parse_result: None,
        };
        mailbox.publish(progress);

        let batch = mailbox.take_batch(100).expect("batch should be available");
        assert_eq!(batch.definition_id, "test_def");
        assert_eq!(batch.parsed_offset, 50);
        assert_eq!(batch.total_bytes, 100);
        assert!(!batch.is_done);

        // 3. Mailbox is drained
        assert!(mailbox.take_batch(100).is_none());

        // 4. Publish completion
        mailbox.publish(ParseProgress {
            definition_id: "test_def".into(),
            fields: Arc::from(vec![].into_boxed_slice()),
            parsed_offset: 100,
            total_bytes: 100,
            is_done: true,
            is_finalizing: false,
            errors: Vec::new(),
            parse_result: Some(Arc::new(ParseResult::empty("test_def".into()))),
        });

        let final_batch = mailbox.take_batch(100).expect("final batch should be available");
        assert!(final_batch.is_done);
        assert!(final_batch.parse_result.is_some());

        // 5. Close mailbox
        mailbox.close();
        assert!(mailbox.closed.load(Ordering::Acquire));
    }

    fn sample_field_chunk(id: &str) -> Arc<[ParsedField]> {
        Arc::from(vec![ParsedField {
            id: id.into(),
            field_type: "u1".into(),
            offset: 0,
            size: 1,
            value: crate::core::structure::FieldValue::U8(1),
            color: crate::core::color::RgbaColor::new(0, 0, 0, 255),
            description: None,
            children: Vec::new(),
            enum_label: None,
            is_instance: false,
        }])
    }

    fn progress_with(fields: Arc<[ParsedField]>, parse_result: Option<Arc<ParseResult>>) -> ParseProgress {
        ParseProgress {
            definition_id: "demo".into(),
            fields,
            parsed_offset: 1,
            total_bytes: 1,
            is_done: parse_result.is_some(),
            is_finalizing: false,
            errors: Vec::new(),
            parse_result,
        }
    }

    #[test]
    fn test_mailbox_enqueue_returns_superseded_chunks_for_drop_outside_lock() {
        let mailbox = ParseUpdateMailbox::new();
        let first = sample_field_chunk("a");
        let second = sample_field_chunk("b");
        assert!(mailbox.enqueue(progress_with(first.clone(), None)).is_empty());
        assert!(mailbox.enqueue(progress_with(second.clone(), None)).is_empty());

        // The final result supersedes both queued partial chunks. They must be handed
        // back so the (potentially huge) Arc drops happen after the mutex is released.
        let discarded = mailbox.enqueue(progress_with(Arc::from(Vec::new()), Some(Arc::new(ParseResult::empty("demo".into())))));
        assert_eq!(discarded.len(), 2, "superseded chunks must be returned to the caller");
        assert!(discarded.iter().any(|c| Arc::ptr_eq(c, &first)));
        assert!(discarded.iter().any(|c| Arc::ptr_eq(c, &second)));

        let batch = mailbox.take_batch(100).expect("final batch");
        assert!(batch.parse_result.is_some());
        assert!(batch.fields.is_empty());
    }

    #[test]
    fn test_structure_service_new() {
        let service = StructureService::new();
        let _cloned = service.clone();
        assert_eq!(format!("{service:?}"), "StructureService");
    }

    #[test]
    fn test_load_ksy_from_path_with_imports() {
        let unique = format!(
            "xvw_ksy_import_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root_dir = std::env::temp_dir().join(unique);
        let common_dir = root_dir.join("common");
        let sub_dir = root_dir.join("formats");
        std::fs::create_dir_all(&common_dir).unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();

        std::fs::write(common_dir.join("item.ksy"), "meta:\n  id: item\nseq:\n  - id: v\n    type: u1\n").unwrap();
        std::fs::write(sub_dir.join("rel.ksy"), "meta:\n  id: rel\nseq:\n  - id: x\n    type: u1\n").unwrap();
        let main_path = sub_dir.join("main.ksy");
        std::fs::write(
            &main_path,
            "meta:\n  id: main\n  imports:\n    - rel\n    - /common/item\nseq:\n  - id: r\n    type: rel\n  - id: i\n    type: item\n",
        )
        .unwrap();

        let loaded = load_ksy_from_path_with_imports(&main_path).unwrap();
        let res = KaitaiInterpreter::new(loaded).parse(&mut KaitaiStream::new(&[0x12, 0x34]));
        assert!(res.errors.is_empty(), "disk import errors: {:?}", res.errors);
        assert_eq!(res.fields[0].children[0].value.to_i64(), 0x12);
        assert_eq!(res.fields[1].children[0].value.to_i64(), 0x34);

        let _ = std::fs::remove_dir_all(&root_dir);
    }

    struct KsyTempDir(std::path::PathBuf);

    impl KsyTempDir {
        fn new(tag: &str) -> Self {
            let unique = format!(
                "xvw_ksy_{tag}_{}_{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            );
            let dir = std::env::temp_dir().join(unique);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for KsyTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn test_load_ksy_for_ui_reports_unresolved_import_as_warning() {
        let dir = KsyTempDir::new("missing_import");
        let main_path = dir.0.join("main.ksy");
        std::fs::write(
            &main_path,
            "meta:\n  id: main\n  imports:\n    - does_not_exist\nseq:\n  - id: a\n    type: u1\n",
        )
        .unwrap();

        let loaded = load_ksy_for_ui(&main_path)
            .ok()
            .expect("definition itself is valid, so loading must still succeed");
        assert_eq!(loaded.ksy.meta.id, "main");
        match loaded.import_warning {
            Some(KsyImportError::ImportNotFound { import_key, .. }) => assert_eq!(import_key, "does_not_exist"),
            other => panic!("expected ImportNotFound warning, got {other:?}"),
        }
    }

    #[test]
    fn test_load_ksy_for_ui_has_no_warning_when_imports_resolve() {
        let dir = KsyTempDir::new("ok_import");
        std::fs::write(dir.0.join("rel.ksy"), "meta:\n  id: rel\nseq:\n  - id: x\n    type: u1\n").unwrap();
        let main_path = dir.0.join("main.ksy");
        std::fs::write(&main_path, "meta:\n  id: main\n  imports:\n    - rel\nseq:\n  - id: r\n    type: rel\n").unwrap();

        let loaded = load_ksy_for_ui(&main_path).ok().expect("load");
        assert!(loaded.import_warning.is_none(), "unexpected warning: {:?}", loaded.import_warning);
    }

    #[test]
    fn test_ksy_import_error_display_is_human_readable() {
        let err = KsyImportError::ImportNotFound {
            import_key: "common/item".into(),
            base_dir: std::path::PathBuf::from("/defs"),
        };
        let text = err.to_string();
        assert!(text.contains("common/item"), "message must name the import: {text}");
        assert!(!text.contains("ImportNotFound"), "message must not be a Debug dump: {text}");
    }

    #[test]
    fn test_load_proto_for_ui_with_imports_and_wkt_fallback() {
        let unique = format!(
            "xvw_proto_import_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let root_dir = std::env::temp_dir().join(unique);
        let common_dir = root_dir.join("common");
        let sub_dir = root_dir.join("services");
        std::fs::create_dir_all(&common_dir).unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();

        std::fs::write(
            common_dir.join("types.proto"),
            "syntax = \"proto3\";\npackage acme.common;\nenum Kind { KIND_UNSPECIFIED = 0; KIND_EVENT = 1; }\n",
        )
        .unwrap();
        let main_path = sub_dir.join("event.proto");
        std::fs::write(
            &main_path,
            r#"syntax = "proto3";
package acme.events;
import "common/types.proto";
import "google/protobuf/timestamp.proto";

message Event {
  acme.common.Kind kind = 1;
  google.protobuf.Timestamp occurred_at = 2;
}
"#,
        )
        .unwrap();

        let schema = load_proto_for_ui(&main_path).unwrap();
        assert_eq!(schema.default_root_message(), Some("acme.events.Event"));
        assert!(schema.enums.contains_key("acme.common.Kind"));
        assert!(schema.messages.contains_key("google.protobuf.Timestamp"));

        let _ = std::fs::remove_dir_all(&root_dir);
    }
}
