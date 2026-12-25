pub mod color;
pub mod components;
pub mod dialogs;
pub mod file_dialog;
pub mod i18n;
pub mod icon;
pub mod menus;
pub mod notification;
pub mod pane;
pub mod panels;
pub mod views;
pub mod workspace;

impl gpui_kit::Global for crate::settings::appearance::Appearance {}
impl gpui_kit::Global for crate::settings::language::Language {}
impl gpui_kit::Global for crate::core::layout::BytesPerRow {}
impl gpui_kit::Global for crate::core::encoding::Encoding {}
impl gpui_kit::Global for crate::core::radix::DisplayRadix {}
impl gpui_kit::Global for crate::core::radix::ByteGroupSize {}
impl gpui_kit::Global for crate::core::radix::ByteOrder {}
impl gpui_kit::Global for crate::core::radix::HexCase {}
impl gpui_kit::Global for crate::core::radix::ByteColoring {}
impl gpui_kit::Global for crate::core::radix::ByteCategoryColors {}
impl gpui_kit::Global for crate::core::structure::StructureYamlShaThreshold {}
impl gpui_kit::Global for crate::core::structure::StructureYamlIncludeOffsets {}
impl gpui_kit::Global for crate::core::editor::OverwriteDeleteBehavior {}
impl gpui_kit::Global for crate::settings::ShowUnsavedChangeMarkers {}
impl gpui_kit::Global for crate::core::diff_export::DiffHtmlExportSettings {}
impl gpui_kit::Global for crate::core::yara::YaraSettings {}

/// Initializes all UI panels, dialogs, views, and menus.
pub fn init(cx: &mut gpui_kit::App) {
    workspace::init(cx);
    workspace::title_bar::init(cx);
    dialogs::new_file_modal::init(cx);
    dialogs::fill_selection_modal::init(cx);
    dialogs::diff_html_export_modal::init(cx);
    dialogs::quick_open_modal::init(cx);
    dialogs::command_palette_modal::init(cx);
    panels::file_tree_panel::init(cx);
    panels::search_panel::init(cx);
    panels::strings_panel::init(cx);
    panels::compression_panel::init(cx);
    panels::struct_tree_panel::init(cx);
    panels::bookmark_panel::init(cx);
    panels::pattern_panel::init(cx);
    panels::yara_panel::init(cx);
    panels::data_inspector_panel::init(cx);
    panels::checksum_panel::init(cx);
    panels::visual_map_panel::init(cx);
    views::editor_view::init(cx);
    views::diff_view::init(cx);
    views::scratchpad_view::init(cx);

    // Register top application menu bar
    menus::update_application_menus(cx);
}
