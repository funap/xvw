use super::CompressionPanelEvent;
use super::model::{
    AddressLabelCache, CachedCompressionState, CompressionResultRow, CompressionStateCache, ScanSignature, build_compression_rows, compression_cell_colors,
    sort_compression_indices,
};
use crate::core::address_map::{AddressMap, MemorySegment};
use crate::core::compression::{CompressedStreamMatch, CompressionAlgorithm};
use crate::core::format::HexCase;
use gpui_kit::component::table::ColumnSort;
use gpui_kit::component::theme::Theme;
use gpui_kit::{EntityId, Hsla, KeyBindingContextPredicate, KeyContext, Rgba};
use std::sync::Arc;

fn make_row(algorithm: CompressionAlgorithm, offset: usize, compressed_len: usize, decompressed_len: usize, preview: &str) -> CompressionResultRow {
    CompressionResultRow {
        algorithm,
        offset,
        compressed_len,
        decompressed_len,
        compressed_label: format!("{compressed_len} B").into(),
        decompressed_label: format!("{decompressed_len} B").into(),
        preview: preview.to_string().into(),
        preview_char_count: preview.chars().count(),
    }
}

#[test]
fn test_compression_cell_colors_match_theme_foregrounds() {
    let theme = Theme::default();
    let colors = compression_cell_colors(&theme);
    assert_eq!(colors.address_color, theme.foreground);
    assert_eq!(colors.size_color, theme.muted_foreground);
    assert_eq!(colors.preview_color, theme.foreground);
}

#[test]
fn test_compression_address_contrast_across_all_embedded_themes() {
    use crate::assets::Assets;
    use crate::theme::{load_themes_from_assets, theme_names};

    let registry = load_themes_from_assets(&Assets);
    let names = theme_names(registry.themes());
    assert!(!names.is_empty());

    fn channel_to_linear(c: f32) -> f32 {
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }

    fn rel_luminance(c: Hsla) -> f32 {
        let rgba = Rgba::from(c);
        0.2126 * channel_to_linear(rgba.r) + 0.7152 * channel_to_linear(rgba.g) + 0.0722 * channel_to_linear(rgba.b)
    }

    fn contrast_ratio(c1: Hsla, c2: Hsla) -> f32 {
        let l1 = rel_luminance(c1);
        let l2 = rel_luminance(c2);
        let (lighter, darker) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (lighter + 0.05) / (darker + 0.05)
    }

    for name in names {
        let config = registry.themes().get(&name).unwrap();
        let mut theme = Theme::default();
        theme.apply_config(config);

        let colors = compression_cell_colors(&theme);
        let ratio = contrast_ratio(colors.address_color, theme.sidebar);
        assert!(
            ratio >= 4.5,
            "Theme '{}' failed WCAG AA contrast for address: ratio was {:.2}:1 (expected >= 4.5:1)",
            name,
            ratio
        );
    }
}

#[test]
fn test_sort_compression_indices_all_columns() {
    let rows = vec![
        make_row(CompressionAlgorithm::Zlib, 0x30, 30, 100, "bbb"),
        make_row(CompressionAlgorithm::Gzip, 0x40, 40, 150, "ddd"),
        make_row(CompressionAlgorithm::Zstd, 0x10, 80, 50, "ccc"),
        make_row(CompressionAlgorithm::Zlib, 0x20, 50, 200, "aaa"),
    ];

    let mut indices = vec![0, 1, 2, 3];
    sort_compression_indices(&rows, &mut indices, Some((0, ColumnSort::Ascending)));
    assert_eq!(indices, vec![2, 3, 0, 1]);

    sort_compression_indices(&rows, &mut indices, Some((1, ColumnSort::Descending)));
    assert_eq!(indices, vec![2, 3, 1, 0]);

    sort_compression_indices(&rows, &mut indices, Some((2, ColumnSort::Descending)));
    assert_eq!(indices, vec![3, 1, 0, 2]);

    sort_compression_indices(&rows, &mut indices, Some((3, ColumnSort::Ascending)));
    assert_eq!(indices, vec![3, 0, 2, 1]);

    sort_compression_indices(&rows, &mut indices, Some((3, ColumnSort::Default)));
    assert_eq!(indices, vec![0, 1, 2, 3]);
}

#[test]
fn test_build_compression_rows_and_address_cache() {
    let matches = [
        CompressedStreamMatch::from_sample(CompressionAlgorithm::Zlib, 0x1A, 42, 128, b"hello zlib"),
        CompressedStreamMatch::from_sample(CompressionAlgorithm::Gzip, 0x4C, 54, 192, b"hello gzip"),
        CompressedStreamMatch::from_sample(CompressionAlgorithm::Zstd, 0x80, 64, 256, b"hello zstd"),
    ];
    let rows = build_compression_rows(&matches);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].algorithm, CompressionAlgorithm::Zlib);
    assert_eq!(rows[0].offset, 0x1A);
    assert_eq!(rows[0].compressed_label.as_ref(), "42 B");
    assert_eq!(rows[0].decompressed_label.as_ref(), "128 B");
    assert_eq!(rows[0].preview.as_ref(), "hello zlib…");
    assert_eq!(rows[0].preview_char_count, 11);

    assert_eq!(rows[1].algorithm, CompressionAlgorithm::Gzip);
    assert_eq!(rows[1].offset, 0x4C);
    assert_eq!(rows[1].compressed_label.as_ref(), "54 B");
    assert_eq!(rows[1].decompressed_label.as_ref(), "192 B");
    assert_eq!(rows[1].preview.as_ref(), "hello gzip…");

    assert_eq!(rows[2].algorithm, CompressionAlgorithm::Zstd);
    assert_eq!(rows[2].offset, 0x80);
    assert_eq!(rows[2].compressed_label.as_ref(), "64 B");
    assert_eq!(rows[2].decompressed_label.as_ref(), "256 B");
    assert_eq!(rows[2].preview.as_ref(), "hello zstd…");

    let map = AddressMap::from_segments(vec![MemorySegment {
        buffer_offset: 0,
        address: 0x0800_0000,
        length: 256,
    }]);
    let mut cache = AddressLabelCache::new(1, None, HexCase::Upper, map, 3);
    assert_eq!(cache.get_or_format(0, 0x1A).as_ref(), "0x0800001A");
    assert_eq!(cache.get_or_format(1, 0x4C).as_ref(), "0x0800004C");
    assert_eq!(cache.get_or_format(2, 0x80).as_ref(), "0x08000080");
    assert!(cache.matches(1, None, HexCase::Upper, 3));
    assert!(!cache.matches(1, None, HexCase::Lower, 3));
}

#[test]
fn test_state_cache_separates_algorithms_evicts_lru_and_clears_editor() {
    let id1 = EntityId::from(1u64);
    let id2 = EntityId::from(2u64);

    let make_state = |results_id: u64| CachedCompressionState {
        results_id,
        rows: Arc::default(),
        is_truncated: false,
        truncation_notice_dismissed: false,
        scan_max_results: crate::settings::DEFAULT_COMPRESSION_MAX_RESULTS,
        selected_index: None,
        scan_signature: Some(ScanSignature {
            content_state: results_id as usize,
            byte_len: 16,
        }),
    };

    let mut cache = CompressionStateCache::new(3);
    cache.insert((id1, CompressionAlgorithm::Zlib), make_state(1));
    cache.insert((id1, CompressionAlgorithm::Gzip), make_state(2));
    cache.insert((id1, CompressionAlgorithm::Zstd), make_state(3));
    assert_eq!(cache.len(), 3);

    // Inserting a fourth entry evicts oldest ((id1, Zlib))
    cache.insert((id2, CompressionAlgorithm::Gzip), make_state(4));
    assert_eq!(cache.len(), 3);
    assert!(cache.take((id1, CompressionAlgorithm::Zlib)).is_none());
    assert_eq!(cache.take((id1, CompressionAlgorithm::Gzip)).unwrap().results_id, 2);
    assert_eq!(cache.take((id1, CompressionAlgorithm::Zstd)).unwrap().results_id, 3);
    assert_eq!(cache.take((id2, CompressionAlgorithm::Gzip)).unwrap().results_id, 4);
    assert_eq!(cache.len(), 0);

    // remove_for_editor removes all algorithms for the edited document while preserving others
    let mut larger_cache = CompressionStateCache::new(5);
    larger_cache.insert((id1, CompressionAlgorithm::Zlib), make_state(10));
    larger_cache.insert((id1, CompressionAlgorithm::Gzip), make_state(11));
    larger_cache.insert((id1, CompressionAlgorithm::Zstd), make_state(12));
    larger_cache.insert((id2, CompressionAlgorithm::Gzip), make_state(13));
    larger_cache.insert((id2, CompressionAlgorithm::Zstd), make_state(14));
    larger_cache.remove_for_editor(id1);
    assert_eq!(larger_cache.len(), 2);
    assert!(larger_cache.take((id1, CompressionAlgorithm::Zlib)).is_none());
    assert!(larger_cache.take((id1, CompressionAlgorithm::Gzip)).is_none());
    assert!(larger_cache.take((id1, CompressionAlgorithm::Zstd)).is_none());
    assert_eq!(larger_cache.take((id2, CompressionAlgorithm::Gzip)).unwrap().results_id, 13);
    assert_eq!(larger_cache.take((id2, CompressionAlgorithm::Zstd)).unwrap().results_id, 14);
}

#[test]
fn test_compression_panel_key_context_predicate() {
    let event = CompressionPanelEvent::FocusEditor;
    assert!(matches!(event, CompressionPanelEvent::FocusEditor));

    let settings_event = CompressionPanelEvent::OpenSettings(crate::ui::views::settings_view::SettingsTarget::CompressionMaxResults);
    assert!(matches!(
        settings_event,
        CompressionPanelEvent::OpenSettings(crate::ui::views::settings_view::SettingsTarget::CompressionMaxResults)
    ));
    assert!(format!("{settings_event:?}").contains("CompressionMaxResults"));

    let parent_ctx = KeyContext::try_from("CompressionPanel").unwrap();
    let child_ctx = KeyContext::try_from("DataTable").unwrap();
    let contexts = vec![parent_ctx, child_ctx];

    let pred_desc = KeyBindingContextPredicate::parse("CompressionPanel > DataTable").unwrap();
    assert!(pred_desc.eval(&contexts));
    assert_eq!(pred_desc.depth_of(&contexts), Some(2));
}

#[test]
fn test_replace_delegate_rows_returns_old_arc_only_when_results_changed() {
    use super::model::replace_delegate_rows;

    let initial: Arc<[CompressionResultRow]> = Arc::from(vec![make_row(CompressionAlgorithm::Zlib, 0x10, 12, 64, "abc")]);
    let next: Arc<[CompressionResultRow]> = Arc::from(vec![make_row(CompressionAlgorithm::Gzip, 0x20, 20, 80, "def")]);
    let mut target = Arc::clone(&initial);

    let same = replace_delegate_rows(false, &mut target, Arc::clone(&initial));
    assert!(same.is_none());

    let old = replace_delegate_rows(true, &mut target, Arc::clone(&next));
    assert!(old.is_some());
    assert!(Arc::ptr_eq(&old.unwrap(), &initial));
    assert!(Arc::ptr_eq(&target, &next));
}

#[test]
fn test_should_apply_table_sort_rejects_stale_results_id() {
    use super::model::should_apply_table_sort;

    assert!(should_apply_table_sort(5, 5));
    assert!(!should_apply_table_sort(4, 5));
}

#[test]
fn test_decompress_menu_disabled_when_scanning_or_decompressing() {
    use super::model::is_decompress_menu_disabled;

    assert!(!is_decompress_menu_disabled(false, false));
    assert!(is_decompress_menu_disabled(true, false));
    assert!(is_decompress_menu_disabled(false, true));
    assert!(is_decompress_menu_disabled(true, true));
}
