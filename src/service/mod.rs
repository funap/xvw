pub mod bookmark_service;
pub mod compression_service;
pub mod diff_service;
pub mod document_service;
pub mod pattern_service;
pub mod scratch_service;
pub mod search_service;
pub mod structure_service;
pub mod yara_service;

pub use bookmark_service::BookmarkService;
pub use compression_service::CompressionService;
pub use diff_service::DiffService;
pub use document_service::DocumentService;
pub use pattern_service::{PatternRegistry, PatternService};
pub use scratch_service::ScratchService;
pub use search_service::SearchService;
pub use structure_service::StructureService;
pub use yara_service::{YaraRegistry, YaraService};

static DEALLOC_RUNTIME: std::sync::OnceLock<tokio::runtime::Handle> = std::sync::OnceLock::new();

/// Registers Tokio's blocking pool as the background deallocation dispatcher for `core::dealloc`.
///
/// Must be called from a thread that has entered the Tokio runtime (the app's main thread does).
/// The runtime handle is captured here because `Handle::try_current()` only succeeds on threads
/// inside the runtime context, which excludes GPUI's background executor threads.
pub fn init_background_dealloc() {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let _ = DEALLOC_RUNTIME.set(handle);
    }
    crate::core::dealloc::register_background_dispatcher(|task| dispatch_with(DEALLOC_RUNTIME.get(), task));
}

/// Runs `task` on the Tokio blocking pool of `handle` when one was captured, otherwise inline.
fn dispatch_with(handle: Option<&tokio::runtime::Handle>, task: Box<dyn FnOnce() + Send>) {
    match handle {
        Some(handle) => {
            handle.spawn_blocking(task);
        }
        None => task(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_with_captured_handle_runs_task_off_the_calling_thread_without_runtime_context() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().expect("runtime");
        let handle = rt.handle().clone();

        // This test thread never entered the runtime, mimicking a GPUI background thread.
        assert!(tokio::runtime::Handle::try_current().is_err());

        let caller = std::thread::current().id();
        let (tx, rx) = std::sync::mpsc::channel();
        dispatch_with(
            Some(&handle),
            Box::new(move || {
                let _ = tx.send(std::thread::current().id());
            }),
        );

        let ran_on = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("task must run");
        assert_ne!(ran_on, caller, "drops must be offloaded to the blocking pool, not run on the caller");
    }

    #[test]
    fn dispatch_without_any_runtime_runs_task_inline() {
        let caller = std::thread::current().id();
        let (tx, rx) = std::sync::mpsc::channel();
        dispatch_with(
            None,
            Box::new(move || {
                let _ = tx.send(std::thread::current().id());
            }),
        );
        assert_eq!(rx.try_recv().expect("inline execution"), caller);
    }
}
