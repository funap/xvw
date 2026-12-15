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
