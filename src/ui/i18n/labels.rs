use crate::service::document_service::OpenedDocumentFormat;
use crate::service::scratch_service::ScratchEntry;
use rust_i18n::t;

/// Returns the localized display label for an [`OpenedDocumentFormat`].
pub fn opened_document_format_label(format: OpenedDocumentFormat) -> String {
    match format {
        OpenedDocumentFormat::Binary => t!("formats.binary").into_owned(),
        OpenedDocumentFormat::Base64 => t!("formats.base64").into_owned(),
        OpenedDocumentFormat::IntelHex => t!("formats.intel_hex").into_owned(),
        OpenedDocumentFormat::MotorolaSrec => t!("formats.motorola_srec").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS19 => t!("formats.motorola_srec_s19").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS28 => t!("formats.motorola_srec_s28").into_owned(),
        OpenedDocumentFormat::MotorolaSrecS37 => t!("formats.motorola_srec_s37").into_owned(),
        OpenedDocumentFormat::HexOrMot => t!("formats.hex_or_mot").into_owned(),
    }
}

/// Returns the localized display title for a [`ScratchEntry`].
pub fn scratch_entry_title(entry: &ScratchEntry) -> String {
    if let Some(title) = &entry.title {
        return title.clone();
    }
    if let Some(id) = entry.id {
        t!("scratchpad.default_title", id = id).into_owned()
    } else {
        entry
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| entry.filename.clone())
    }
}

/// Formats a [`ScratchEntry`] label for menus and dropdown lists.
pub fn scratch_entry_menu_label(entry: &ScratchEntry) -> String {
    let title = scratch_entry_title(entry);
    if title != entry.filename {
        format!("{title} ({})", entry.filename)
    } else {
        title
    }
}
