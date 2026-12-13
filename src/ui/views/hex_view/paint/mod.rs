mod changes;
mod color;
mod description;
mod glyphs;
mod ime;
mod row;
mod scrollbar;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub use changes::{compute_ascii_row_change_markers, compute_hex_row_change_markers, gutter_bar_bounds};
pub use color::{
    HIGHLIGHT_PRIORITY_BOOKMARK, HIGHLIGHT_PRIORITY_OVERLAY, HighlightStyle, SearchHighlightColors, UnsavedChangeColors, blend_opaque, ensure_contrast,
    selection_background_color,
};
#[cfg(test)]
pub use color::{highlight_color_for_range, highlight_style_for_range};
#[cfg(test)]
pub use description::resolve_structure_row_flags;
pub use description::{CHEVRON_ICON_GAP, CHEVRON_ICON_SIZE, DescriptionPalette, calculate_description_indent_level};
pub use glyphs::flush_column_fade_runs;
pub use ime::{ImePreeditPaintParams, ime_preedit_range_bounds, paint_ime_preedit};
#[cfg(test)]
pub use row::is_cursor_row;
pub use row::{RowPaintParams, paint_hex_row, row_byte_range};
pub use scrollbar::{CachedScrollbarMarks, ScrollbarMarksCacheKey, ScrollbarSearchMarksInput, paint_scrollbar};
#[cfg(test)]
pub use scrollbar::{collect_scrollbar_marks, collect_unsaved_scrollbar_marks};
