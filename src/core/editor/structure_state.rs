use crate::core::structure::KsyDefinition;
use crate::core::structure::protobuf::ProtobufParseConfig;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Active structure target queued for debounced asynchronous reparse.
#[derive(Clone, Debug)]
pub enum StructureReparseTarget {
    Kaitai(Arc<KsyDefinition>),
    Protobuf(Arc<ProtobufParseConfig>),
}

/// Represents the lifecycle status of structure parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StructureParseStatus {
    #[default]
    Idle,
    Parsing,
    Finalizing,
}

/// Encapsulates Kaitai Struct parsing and inline visualization state for [`Editor`].
#[derive(Clone, Debug)]
pub struct EditorStructureState {
    pub status: StructureParseStatus,
    pub progress_offset: usize,
    pub total_size: usize,
    pub generation: usize,
    pub cancel_token: Option<Arc<AtomicBool>>,
    /// Enables background reparsing after document edits.
    pub is_async: bool,
    #[cfg(test)]
    pub(crate) sync_reparse_on_edit: bool,
    /// Set after an edit until the UI starts the debounced background parse.
    pub reparse_requested: bool,
    pub collapsed_struct_ids: Arc<HashSet<String>>,
    pub show_inline_structure_view: bool,
    layout_version: u64,
}

impl Default for EditorStructureState {
    fn default() -> Self {
        Self {
            status: StructureParseStatus::Idle,
            progress_offset: 0,
            total_size: 0,
            generation: 0,
            cancel_token: None,
            is_async: false,
            #[cfg(test)]
            sync_reparse_on_edit: false,
            reparse_requested: false,
            collapsed_struct_ids: Arc::new(HashSet::new()),
            show_inline_structure_view: true,
            layout_version: 0,
        }
    }
}

impl EditorStructureState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Monotonically increasing version bumped whenever structure visibility,
    /// collapsed container state, or parse lifecycle status changes.
    #[inline]
    pub fn layout_version(&self) -> u64 {
        self.layout_version
    }

    #[inline]
    pub(crate) fn bump_layout_version(&mut self) {
        self.layout_version = self.layout_version.wrapping_add(1);
    }

    #[inline]
    pub fn is_idle(&self) -> bool {
        matches!(self.status, StructureParseStatus::Idle)
    }

    /// Returns true while asynchronous structure parsing or index finalization is in progress.
    #[inline]
    pub fn is_parse_in_progress(&self) -> bool {
        !self.is_idle()
    }

    #[inline]
    pub fn is_parsing(&self) -> bool {
        matches!(self.status, StructureParseStatus::Parsing)
    }

    #[inline]
    pub fn is_finalizing(&self) -> bool {
        matches!(self.status, StructureParseStatus::Finalizing)
    }

    #[inline]
    pub fn set_idle(&mut self) {
        if self.status != StructureParseStatus::Idle {
            self.status = StructureParseStatus::Idle;
            self.bump_layout_version();
        }
    }

    #[inline]
    pub fn set_parsing(&mut self) {
        if self.status != StructureParseStatus::Parsing {
            self.status = StructureParseStatus::Parsing;
            self.bump_layout_version();
        }
    }

    #[inline]
    pub fn set_finalizing(&mut self) {
        if self.status != StructureParseStatus::Finalizing {
            self.status = StructureParseStatus::Finalizing;
            self.bump_layout_version();
        }
    }

    pub fn cancel(&mut self) {
        if let Some(token) = self.cancel_token.take() {
            token.store(true, Ordering::SeqCst);
        }
        self.generation = self.generation.wrapping_add(1);
        self.reparse_requested = false;
        self.status = StructureParseStatus::Idle;
        self.bump_layout_version();
    }

    pub fn reset_progress(&mut self) {
        self.progress_offset = 0;
        self.total_size = 0;
        self.status = StructureParseStatus::Idle;
        self.bump_layout_version();
    }

    pub fn toggle_collapsed(&mut self, struct_id: &str) {
        let set = Arc::make_mut(&mut self.collapsed_struct_ids);
        if set.contains(struct_id) {
            set.remove(struct_id);
        } else {
            set.insert(struct_id.to_string());
        }
        self.bump_layout_version();
    }

    pub fn is_collapsed(&self, struct_id: &str) -> bool {
        self.collapsed_struct_ids.contains(struct_id)
    }

    pub fn is_struct_collapsed(&self, collapse_key: &str, struct_id: &str) -> bool {
        self.collapsed_struct_ids.contains(collapse_key) || self.collapsed_struct_ids.contains(struct_id)
    }

    pub fn toggle_inline_view(&mut self) {
        self.show_inline_structure_view = !self.show_inline_structure_view;
        self.bump_layout_version();
    }

    pub fn pending_reparse(&self, ksy: Option<&Arc<KsyDefinition>>, protobuf: Option<&Arc<ProtobufParseConfig>>) -> Option<(StructureReparseTarget, usize)> {
        if !self.reparse_requested {
            return None;
        }
        if let Some(k) = ksy {
            Some((StructureReparseTarget::Kaitai(k.clone()), self.generation))
        } else {
            protobuf.map(|cfg| (StructureReparseTarget::Protobuf(cfg.clone()), self.generation))
        }
    }

    pub fn take_reparse_request(
        &mut self,
        generation: usize,
        ksy: Option<&Arc<KsyDefinition>>,
        protobuf: Option<&Arc<ProtobufParseConfig>>,
    ) -> Option<StructureReparseTarget> {
        if !self.reparse_requested || self.generation != generation {
            return None;
        }
        self.reparse_requested = false;
        if let Some(k) = ksy {
            Some(StructureReparseTarget::Kaitai(k.clone()))
        } else {
            protobuf.map(|cfg| StructureReparseTarget::Protobuf(cfg.clone()))
        }
    }

    pub fn start_async_parse(&mut self, total_size: usize, cancel_token: Arc<AtomicBool>) {
        self.cancel();
        self.is_async = true;
        #[cfg(test)]
        {
            self.sync_reparse_on_edit = false;
        }
        self.reparse_requested = false;
        self.status = StructureParseStatus::Parsing;
        self.progress_offset = 0;
        self.total_size = total_size;
        self.cancel_token = Some(cancel_token);
        self.bump_layout_version();
    }

    pub fn finish_parse(&mut self) {
        self.status = StructureParseStatus::Idle;
        self.bump_layout_version();
    }
}
