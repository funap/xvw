use super::filter_commands;
use crate::ui::menus::{MenuDef, MenuEditorState, MenuItemDef, PaletteCommand};

fn make_test_commands() -> Vec<PaletteCommand> {
    let menus = vec![
        MenuDef {
            name: "File".into(),
            items: vec![
                MenuItemDef::action("New File...", crate::actions::NewFile),
                MenuItemDef::action_with_condition("Save", crate::actions::Save, |s| s.has_doc && !s.is_read_only),
            ],
        },
        MenuDef {
            name: "Edit".into(),
            items: vec![
                MenuItemDef::action_with_condition("Undo", crate::actions::Undo, |s| s.can_undo),
                MenuItemDef::submenu("Copy As", vec![MenuItemDef::action("as Hex Dump", crate::actions::CopyAsHexDump)]),
            ],
        },
    ];
    crate::ui::menus::collect_palette_commands(&menus)
}

#[test]
fn test_filter_commands_empty_query() {
    let commands = make_test_commands();
    let state = MenuEditorState::default();
    let items = filter_commands(&commands, "", &state);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].title, "File: New File...");
    assert_eq!(items[1].title, "File: Save");
    assert_eq!(items[2].title, "Edit: Undo");
    assert_eq!(items[3].title, "Edit: Copy As > as Hex Dump");
}

#[test]
fn test_filter_commands_matching() {
    let commands = make_test_commands();
    let state = MenuEditorState {
        has_doc: true,
        is_read_only: false,
        ..Default::default()
    };

    // Query "Save"
    let items = filter_commands(&commands, "Save", &state);
    assert!(!items.is_empty());
    assert_eq!(items[0].title, "File: Save");
    assert!(items[0].is_executable);
    assert!(!items[0].title_matches.is_empty());

    // Query "Hex"
    let items_hex = filter_commands(&commands, "Hex", &state);
    assert_eq!(items_hex.len(), 1);
    assert_eq!(items_hex[0].title, "Edit: Copy As > as Hex Dump");
}

#[test]
fn test_filter_commands_executable_priority() {
    let commands = make_test_commands();
    // State where Undo is disabled (can_undo = false)
    let state = MenuEditorState {
        can_undo: false,
        ..Default::default()
    };
    let items = filter_commands(&commands, "Undo", &state);
    assert_eq!(items.len(), 1);
    assert!(!items[0].is_executable);
}

#[test]
fn test_filter_real_panel_commands() {
    let menus = crate::ui::menus::application_menus();
    let commands = crate::ui::menus::collect_palette_commands(&menus);
    let state = MenuEditorState::default();

    // Searching "Inspector" finds the Inspector panel
    let inspector_results = filter_commands(&commands, "Inspector", &state);
    assert!(!inspector_results.is_empty());
    assert_eq!(inspector_results[0].title, "View: Panels > Inspector");

    // Searching "Search" finds the Search panel
    let search_results = filter_commands(&commands, "Panels Search", &state);
    assert!(!search_results.is_empty());
    assert_eq!(search_results[0].title, "View: Panels > Search");
}

#[test]
fn test_palette_dimensions_consistency() {
    use crate::ui::dialogs::common::{PALETTE_LIST_HEIGHT, PALETTE_WIDTH};

    // Both Command Palette and Quick Open share these exact dimensions
    assert_eq!(PALETTE_WIDTH, 580.0);
    assert_eq!(PALETTE_LIST_HEIGHT, 320.0);
}

#[test]
fn test_filter_commands_no_limit() {
    let mut commands = Vec::new();
    for i in 0..150 {
        commands.push(PaletteCommand {
            category: "Test".into(),
            label: format!("Command {i}").into(),
            title: format!("Test: Command {i}").into(),
            english_label: None,
            english_title: None,
            shortcut: None,
            action: std::sync::Arc::new(|| Box::new(crate::actions::NewFile)),
            is_enabled: None,
        });
    }
    let state = MenuEditorState::default();

    // Empty query returns all commands without limit
    let items_empty = filter_commands(&commands, "", &state);
    assert_eq!(items_empty.len(), 150);

    // Matching query returns all matching commands without limit
    let items_match = filter_commands(&commands, "Command", &state);
    assert_eq!(items_match.len(), 150);
}

#[test]
fn test_strip_category_prefix_splits_category_and_label_matches() {
    use super::strip_category_prefix;

    // "File: Open File..." -> category "File" (0..4), ": " (4..6), label "Open File..." (6..)
    let (label, cat_m, lbl_m) = strip_category_prefix("File: Open File...", "File", &[0, 2, 6, 11]);
    assert_eq!(label, "Open File...");
    assert_eq!(cat_m, vec![0, 2]);
    assert_eq!(lbl_m, vec![0, 5]);

    // Non-matching prefix falls back to full title
    let (fallback, cat_empty, all_m) = strip_category_prefix("Custom Action", "Other", &[0, 7]);
    assert_eq!(fallback, "Custom Action");
    assert!(cat_empty.is_empty());
    assert_eq!(all_m, vec![0, 7]);
}

#[test]
fn test_strip_category_prefix_multibyte_utf8_localized_matches() {
    use super::strip_category_prefix;
    use crate::core::fuzzy_matcher::FuzzyMatcher;

    let category = "編集";
    let label = "選択範囲を塗りつぶす...";
    let title = format!("{category}: {label}");

    let mut matcher = FuzzyMatcher::new("編選択");
    let (_, positions) = matcher.score_match_with_positions(&title).expect("UTF-8 fuzzy match");

    let (stripped, cat_matches, lbl_matches) = strip_category_prefix(&title, category, &positions);
    assert_eq!(stripped, label);
    assert_eq!(cat_matches, vec![0]);
    assert_eq!(lbl_matches, vec![0, '選'.len_utf8()]);
    for &pos in &cat_matches {
        assert!(category.is_char_boundary(pos));
    }
    for &pos in &lbl_matches {
        assert!(stripped.is_char_boundary(pos));
    }
}

#[test]
fn test_japanese_locale_matches_both_japanese_and_english_queries() {
    use crate::settings::language::LOCALE_JA;

    let commands = crate::ui::menus::application_palette_commands_for_locale_with_scratches(LOCALE_JA, &[]);
    let state = MenuEditorState {
        has_doc: true,
        is_read_only: false,
        ..Default::default()
    };

    // English query "Save As" hits the localized Japanese command without turning on IME
    let en_results = filter_commands(&commands, "Save As", &state);
    assert!(!en_results.is_empty());
    assert_eq!(en_results[0].title, "ファイル: 名前を付けて保存...");
    assert_eq!(en_results[0].english_title.as_deref(), Some("File: Save As..."));
    assert!(en_results[0].title_matches.is_empty());
    assert!(!en_results[0].english_title_matches.is_empty());
    for &pos in &en_results[0].english_title_matches {
        assert!(en_results[0].english_title.as_deref().unwrap().is_char_boundary(pos));
    }

    // English category + submenu query "Panels Search" hits localized panel command
    let en_panel_results = filter_commands(&commands, "Panels Search", &state);
    assert!(!en_panel_results.is_empty());
    assert_eq!(en_panel_results[0].title, "表示: パネル > 検索");
    assert_eq!(en_panel_results[0].english_title.as_deref(), Some("View: Panels > Search"));
    assert!(!en_panel_results[0].english_title_matches.is_empty());

    // Native Japanese query still hits and highlights title_matches
    let ja_results = filter_commands(&commands, "名前を付けて保存", &state);
    assert!(!ja_results.is_empty());
    assert_eq!(ja_results[0].title, "ファイル: 名前を付けて保存...");
    assert!(!ja_results[0].title_matches.is_empty());
    assert!(ja_results[0].english_title_matches.is_empty());
    for &pos in &ja_results[0].title_matches {
        assert!(ja_results[0].title.is_char_boundary(pos));
    }
}

#[test]
fn test_all_non_english_locales_support_english_and_native_search() {
    use crate::settings::language::{LOCALE_ES, LOCALE_FR, LOCALE_IT, LOCALE_JA, LOCALE_PT_BR, LOCALE_ZH_CN};

    let state = MenuEditorState {
        has_doc: true,
        is_read_only: false,
        ..Default::default()
    };

    for (locale, expected_save_title, native_query) in [
        (LOCALE_JA, "ファイル: 保存", "保存"),
        (LOCALE_ZH_CN, "文件: 保存", "保存"),
        (LOCALE_ES, "Archivo: Guardar", "Guardar"),
        (LOCALE_FR, "Fichier: Enregistrer", "Enregistrer"),
        (LOCALE_PT_BR, "Arquivo: Salvar", "Salvar"),
        (LOCALE_IT, "File: Salva", "Salva"),
    ] {
        let commands = crate::ui::menus::application_palette_commands_for_locale_with_scratches(locale, &[]);

        let en_hits = filter_commands(&commands, "File Save", &state);
        assert!(
            en_hits.iter().any(|item| item.title == expected_save_title),
            "English query 'File Save' did not hit '{expected_save_title}' in locale '{locale}'"
        );
        assert_eq!(
            en_hits[0].title, expected_save_title,
            "English query 'File Save' should rank '{expected_save_title}' first in locale '{locale}'"
        );
        assert_eq!(en_hits[0].english_title.as_deref(), Some("File: Save"));

        let native_hits = filter_commands(&commands, native_query, &state);
        assert_eq!(
            native_hits[0].title, expected_save_title,
            "Native query '{native_query}' should rank '{expected_save_title}' first in locale '{locale}'"
        );
        assert!(!native_hits[0].title_matches.is_empty());
    }
}

#[test]
fn test_english_locale_omits_redundant_english_aliases() {
    use crate::settings::language::LOCALE_EN;

    let commands = crate::ui::menus::application_palette_commands_for_locale_with_scratches(LOCALE_EN, &[]);
    let state = MenuEditorState::default();

    let all_items = filter_commands(&commands, "", &state);
    assert!(!all_items.is_empty());
    assert!(all_items.iter().all(|item| item.english_title.is_none()));

    let hits = filter_commands(&commands, "Inspector", &state);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].title, "View: Panels > Inspector");
    assert!(hits[0].english_title.is_none());
    assert!(hits[0].english_title_matches.is_empty());
}

#[test]
fn test_dual_match_highlights_both_localized_and_english_titles() {
    use crate::settings::language::LOCALE_JA;

    let commands = crate::ui::menus::application_palette_commands_for_locale_with_scratches(LOCALE_JA, &[]);
    let state = MenuEditorState {
        has_doc: true,
        ..Default::default()
    };

    let hits = filter_commands(&commands, "Base64", &state);
    assert!(!hits.is_empty());
    let first = &hits[0];
    assert!(first.title.contains("Base64"));
    assert!(first.english_title.as_deref().is_some_and(|t| t.contains("Base64")));
    assert!(!first.title_matches.is_empty());
    assert!(!first.english_title_matches.is_empty());
}

#[test]
fn test_english_alias_tie_breaking_and_disabled_priority() {
    let commands = vec![
        PaletteCommand {
            category: "ファイル".into(),
            label: "開く".into(),
            title: "ファイル: 開く".into(),
            english_label: Some("Open".into()),
            english_title: Some("File: Open".into()),
            shortcut: None,
            action: std::sync::Arc::new(|| Box::new(crate::actions::OpenFileDialog)),
            is_enabled: None,
        },
        PaletteCommand {
            category: "File".into(),
            label: "Open".into(),
            title: "File: Open".into(),
            english_label: None,
            english_title: None,
            shortcut: None,
            action: std::sync::Arc::new(|| Box::new(crate::actions::OpenFileDialog)),
            is_enabled: None,
        },
        PaletteCommand {
            category: "編集".into(),
            label: "元に戻す".into(),
            title: "編集: 元に戻す".into(),
            english_label: Some("Undo".into()),
            english_title: Some("Edit: Undo".into()),
            shortcut: None,
            action: std::sync::Arc::new(|| Box::new(crate::actions::Undo)),
            is_enabled: Some(|s| s.can_undo),
        },
    ];

    let state = MenuEditorState {
        can_undo: false,
        ..Default::default()
    };

    // On an exact score tie, direct primary title match ranks ahead of alias-only match
    let open_hits = filter_commands(&commands, "File: Open", &state);
    assert_eq!(open_hits.len(), 2);
    assert_eq!(open_hits[0].title, "File: Open");
    assert_eq!(open_hits[1].title, "ファイル: 開く");

    // Disabled command matched via English alias still preserves is_executable = false
    let undo_hits = filter_commands(&commands, "Undo", &state);
    assert_eq!(undo_hits.len(), 1);
    assert_eq!(undo_hits[0].title, "編集: 元に戻す");
    assert!(!undo_hits[0].is_executable);
}

fn make_palette_item(index: usize, is_executable: bool, has_english_title: bool) -> super::CommandPaletteItem {
    super::CommandPaletteItem {
        command_index: index,
        category: if has_english_title { "編集" } else { "Edit" }.to_string(),
        label: format!("Item {index}"),
        title: format!("Edit: Item {index}"),
        english_title: has_english_title.then(|| format!("Edit: Item {index}")),
        shortcut: None,
        is_executable,
        score: if is_executable { 1 } else { 0 },
        title_matches: Vec::new(),
        english_title_matches: Vec::new(),
    }
}

fn assert_row_strictly_visible(row_heights: &[f32], target: usize, scroll_y: f32, viewport_height: f32, context: &str) {
    let top: f32 = row_heights[..target].iter().sum();
    let bottom = top + row_heights[target];
    let screen_top = top + scroll_y;
    let screen_bottom = bottom + scroll_y;
    assert!(
        screen_top >= -1e-3 && screen_bottom <= viewport_height + 1e-3,
        "{context}: row {target} [{screen_top}, {screen_bottom}] out of viewport [0, {viewport_height}] (scroll_y={scroll_y})"
    );
}

#[test]
fn test_row_heights_and_container_height_snapping() {
    use super::{compute_list_container_height, compute_row_heights, item_row_height_px, snap_to_device_pixel};
    use crate::ui::dialogs::common::PALETTE_LIST_HEIGHT;

    let en_item = make_palette_item(0, true, false);
    let ja_item = make_palette_item(1, true, true);
    let mixed = vec![en_item.clone(), ja_item.clone()];

    assert_eq!(item_row_height_px(&en_item, 16.0), 36.0);
    assert_eq!(item_row_height_px(&ja_item, 16.0), 54.0);

    for scale in [1.0_f32, 1.25, 1.5, 2.0] {
        let heights = compute_row_heights(&mixed, 16.0, scale);
        assert_eq!(heights.len(), 2);
        assert_eq!(heights[0], snap_to_device_pixel(36.0, scale));
        assert_eq!(heights[1], snap_to_device_pixel(54.0, scale));
        assert!(heights[1] > heights[0]);

        let expected_pad = snap_to_device_pixel(4.0, scale);
        let container_h = compute_list_container_height(&heights, 16.0, scale);
        assert!((container_h - (heights[0] + heights[1] + expected_pad * 2.0)).abs() < 1e-4);
    }

    // Invalid scale factor falls back to rounding cleanly
    assert_eq!(snap_to_device_pixel(36.4, 0.0), 36.0);
    assert_eq!(snap_to_device_pixel(36.6, f32::NAN), 37.0);

    // Large lists cap at PALETTE_LIST_HEIGHT
    let many: Vec<_> = (0..50).map(|i| make_palette_item(i, true, true)).collect();
    let many_heights = compute_row_heights(&many, 16.0, 1.0);
    assert_eq!(compute_list_container_height(&many_heights, 16.0, 1.0), PALETTE_LIST_HEIGHT);
}

#[test]
fn test_first_enabled_and_step_executable_index() {
    use super::{first_enabled_index, step_executable_index};

    // Empty list
    assert_eq!(first_enabled_index(&[]), None);
    assert_eq!(step_executable_index(&[], None, 1), None);
    assert_eq!(step_executable_index(&[], None, -1), None);

    // All disabled
    let all_disabled: Vec<_> = (0..5).map(|i| make_palette_item(i, false, true)).collect();
    assert_eq!(first_enabled_index(&all_disabled), None);
    assert_eq!(step_executable_index(&all_disabled, None, 1), None);
    assert_eq!(step_executable_index(&all_disabled, Some(0), -1), None);

    // Single enabled item returns itself on Up and Down so caller can scroll it back into view
    let mut single_enabled: Vec<_> = (0..10).map(|i| make_palette_item(i, false, false)).collect();
    single_enabled[6].is_executable = true;
    assert_eq!(first_enabled_index(&single_enabled), Some(6));
    assert_eq!(step_executable_index(&single_enabled, Some(6), -1), Some(6));
    assert_eq!(step_executable_index(&single_enabled, Some(6), 1), Some(6));

    // Leading disabled block (0..5), large middle disabled block (10..50), trailing disabled block (55..60)
    let items: Vec<_> = (0..60)
        .map(|i| {
            let enabled = (5..10).contains(&i) || (50..55).contains(&i);
            make_palette_item(i, enabled, false)
        })
        .collect();

    assert_eq!(first_enabled_index(&items), Some(5));
    // Wrap Up from first enabled skips trailing disabled items (55..60)
    assert_eq!(step_executable_index(&items, Some(5), -1), Some(54));
    // Step Up across middle disabled block (10..50)
    assert_eq!(step_executable_index(&items, Some(50), -1), Some(9));
    // Step Down across middle disabled block (10..50)
    assert_eq!(step_executable_index(&items, Some(9), 1), Some(50));
    // Wrap Down from last enabled skips leading disabled items (0..5)
    assert_eq!(step_executable_index(&items, Some(54), 1), Some(5));
}

#[test]
fn test_page_executable_index_handles_mixed_heights_and_disabled_blocks() {
    use super::{compute_row_heights, page_executable_index};

    // Alternating 1-line (36px) and 2-line (54px) rows, viewport = 180px
    let mut items: Vec<_> = (0..40).map(|i| make_palette_item(i, true, i % 2 == 1)).collect();
    for item in &mut items[10..25] {
        item.is_executable = false;
    }
    let heights = compute_row_heights(&items, 16.0, 1.0);
    let viewport = 180.0;

    // Starting at 0: rows 1..=4 sum to 54+36+54+36 = 180 -> lands on 4
    assert_eq!(page_executable_index(&items, &heights, Some(0), viewport, 1), Some(4));

    // Stepping down into the disabled block [10..25) picks the last executable row before it (9)
    assert_eq!(page_executable_index(&items, &heights, Some(8), viewport, 1), Some(9));

    // From 9, the entire page span is inside disabled [10..25), so it advances to first executable below (25)
    assert_eq!(page_executable_index(&items, &heights, Some(9), viewport, 1), Some(25));

    // Stepping up from 25 skips disabled [10..25) and lands on 9
    assert_eq!(page_executable_index(&items, &heights, Some(25), viewport, -1), Some(9));

    // Clamps without wrapping at start and end
    assert_eq!(page_executable_index(&items, &heights, Some(0), viewport, -1), Some(0));
    assert_eq!(page_executable_index(&items, &heights, Some(39), viewport, 1), Some(39));
}

#[test]
fn test_full_navigation_visibility_and_zero_drift_real_locales() {
    use super::{
        LIST_PADDING_REM, compute_row_heights, first_enabled_index, nearest_scroll_offset, page_executable_index, snap_to_device_pixel, step_executable_index,
    };
    use crate::settings::language::{LOCALE_EN, LOCALE_JA};
    use crate::ui::dialogs::common::PALETTE_LIST_HEIGHT;

    let rem_size = 16.0;
    let scale = 1.0;
    let pad = snap_to_device_pixel(rem_size * LIST_PADDING_REM, scale);
    let viewport_height = PALETTE_LIST_HEIGHT - pad * 2.0;

    let scenarios = [
        ("ja_default", LOCALE_JA, MenuEditorState::default()),
        (
            "ja_has_doc",
            LOCALE_JA,
            MenuEditorState {
                has_doc: true,
                has_non_empty_doc: true,
                ..Default::default()
            },
        ),
        ("en_default", LOCALE_EN, MenuEditorState::default()),
        (
            "en_has_doc",
            LOCALE_EN,
            MenuEditorState {
                has_doc: true,
                has_non_empty_doc: true,
                ..Default::default()
            },
        ),
    ];

    for (name, locale, state) in scenarios {
        let commands = crate::ui::menus::application_palette_commands_for_locale_with_scratches(locale, &[]);
        let items = filter_commands(&commands, "", &state);
        let row_heights = compute_row_heights(&items, rem_size, scale);
        let executable_count = items.iter().filter(|i| i.is_executable).count();
        assert!(executable_count > 1, "{name} should have multiple executable commands");

        let mut selected = first_enabled_index(&items).expect("first executable");
        let mut scroll_y = nearest_scroll_offset(&row_heights, selected, 0.0, viewport_height);
        assert_row_strictly_visible(&row_heights, selected, scroll_y, viewport_height, name);

        // Walk UP through every single executable item (starting from wrap at top down to bottom and back to top)
        for step in 0..=executable_count {
            selected = step_executable_index(&items, Some(selected), -1).expect("next up");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            let ctx = format!("{name} up#{step}");
            assert_row_strictly_visible(&row_heights, selected, scroll_y, viewport_height, &ctx);

            // Simulate repeated idle redraws (e.g., 500ms cursor blink): row heights and scroll offset must not drift
            let idle_scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_eq!(idle_scroll_y, scroll_y, "{ctx}: scroll offset drifted on idle redraw");
        }

        // Walk DOWN through every executable item
        for step in 0..=executable_count {
            selected = step_executable_index(&items, Some(selected), 1).expect("next down");
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_row_strictly_visible(&row_heights, selected, scroll_y, viewport_height, &format!("{name} down#{step}"));
        }

        // PageDown to bottom then PageUp to top
        for _ in 0..40 {
            let next = page_executable_index(&items, &row_heights, Some(selected), viewport_height, 1).expect("page down");
            selected = next;
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_row_strictly_visible(&row_heights, selected, scroll_y, viewport_height, &format!("{name} page_down"));
        }
        for _ in 0..40 {
            let next = page_executable_index(&items, &row_heights, Some(selected), viewport_height, -1).expect("page up");
            selected = next;
            scroll_y = nearest_scroll_offset(&row_heights, selected, scroll_y, viewport_height);
            assert_row_strictly_visible(&row_heights, selected, scroll_y, viewport_height, &format!("{name} page_up"));
        }
    }
}

#[test]
fn test_leading_disabled_and_single_enabled_scroll_recovery() {
    use super::{compute_row_heights, first_enabled_index, nearest_scroll_offset, step_executable_index};

    let viewport_height = 312.0;

    // Leading items 0..16 disabled, row 16 enabled (2-line JA height = 54px -> origin = 864px)
    let leading_disabled: Vec<_> = (0..25).map(|i| make_palette_item(i, i >= 16, true)).collect();
    let heights = compute_row_heights(&leading_disabled, 16.0, 1.0);
    let initial = first_enabled_index(&leading_disabled).unwrap();
    assert_eq!(initial, 16);
    let scroll_y = nearest_scroll_offset(&heights, initial, 0.0, viewport_height);
    assert_row_strictly_visible(&heights, initial, scroll_y, viewport_height, "leading_disabled");

    // Single enabled item at index 20, scrolled away to top (0.0) by mouse wheel, then pressing Up reveals it
    let mut single: Vec<_> = (0..25).map(|i| make_palette_item(i, false, true)).collect();
    single[20].is_executable = true;
    let single_heights = compute_row_heights(&single, 16.0, 1.0);
    let next = step_executable_index(&single, Some(20), -1).unwrap();
    assert_eq!(next, 20);
    let recovered_scroll_y = nearest_scroll_offset(&single_heights, next, 0.0, viewport_height);
    assert_row_strictly_visible(&single_heights, next, recovered_scroll_y, viewport_height, "single_enabled_recovery");
}
