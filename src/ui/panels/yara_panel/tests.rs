use super::model::{
    CachedYaraState, RESULT_PAGE_STEP, ResultRowItem, ScanSignature, YaraDismissedBanners, YaraStateCache, build_visible_result_rows, format_elapsed,
    format_yara_address, step_selection, step_selection_by,
};
use crate::core::format::HexCase;
use crate::core::yara::model::{YaraMatchSpan, YaraMetaValue, YaraPatternMatch, YaraRuleMatch};
use crate::core::yara::{YaraResultSort, YaraScanResult, YaraScanScope};
use std::collections::HashSet;
use std::sync::Arc;

fn sample_result() -> YaraScanResult {
    YaraScanResult {
        rules: vec![
            YaraRuleMatch {
                identifier: "rule_b".to_string(),
                namespace: "ns".to_string(),
                source_path: None,
                tags: vec!["tag1".to_string()],
                metadata: vec![
                    ("desc".to_string(), YaraMetaValue::String("sample".to_string())),
                    ("author".to_string(), YaraMetaValue::String("tester".to_string())),
                ],
                patterns: vec![YaraPatternMatch {
                    identifier: "$a".to_string(),
                    matches: vec![
                        YaraMatchSpan {
                            offset: 0x10,
                            len: 4,
                            preview: "TEST".to_string(),
                        },
                        YaraMatchSpan {
                            offset: 0x20,
                            len: 4,
                            preview: "TEST".to_string(),
                        },
                    ],
                    truncated: false,
                }],
            },
            YaraRuleMatch {
                identifier: "rule_a".to_string(),
                namespace: "ns".to_string(),
                source_path: None,
                tags: vec![],
                metadata: vec![],
                patterns: vec![],
            },
        ],
        diagnostics: vec![],
        compiled_file_count: 1,
        skipped_file_count: 0,
        elapsed_ms: 42,
        timed_out: false,
        cancelled: false,
    }
}

#[test]
fn build_visible_result_rows_respects_expand_and_sort() {
    let result = sample_result();
    let mut expanded_rules = HashSet::new();
    let mut expanded_patterns = HashSet::new();

    let collapsed = build_visible_result_rows(&result, "", YaraResultSort::RuleName, &expanded_rules, &expanded_patterns);
    assert_eq!(collapsed, vec![ResultRowItem::Rule { rule_idx: 1 }, ResultRowItem::Rule { rule_idx: 0 }]);

    expanded_rules.insert(0);
    let rule_open = build_visible_result_rows(&result, "", YaraResultSort::RuleName, &expanded_rules, &expanded_patterns);
    assert_eq!(
        rule_open,
        vec![
            ResultRowItem::Rule { rule_idx: 1 },
            ResultRowItem::Rule { rule_idx: 0 },
            ResultRowItem::Meta { rule_idx: 0, meta_idx: 0 },
            ResultRowItem::Meta { rule_idx: 0, meta_idx: 1 },
            ResultRowItem::Pattern { rule_idx: 0, pattern_idx: 0 },
        ]
    );

    expanded_patterns.insert((0, 0));
    let full = build_visible_result_rows(&result, "", YaraResultSort::RuleName, &expanded_rules, &expanded_patterns);
    assert_eq!(full.len(), 7);
    assert_eq!(
        full[5],
        ResultRowItem::Match {
            rule_idx: 0,
            pattern_idx: 0,
            match_idx: 0
        }
    );
    assert_eq!(
        full[6],
        ResultRowItem::Match {
            rule_idx: 0,
            pattern_idx: 0,
            match_idx: 1
        }
    );
}

#[test]
fn formatting_and_navigation_helpers() {
    assert_eq!(format_yara_address(0x1a2b, HexCase::Lower), "0x00001a2b");
    assert_eq!(format_yara_address(0x1a2b, HexCase::Upper), "0x00001A2B");
    assert_eq!(format_elapsed(120), "120 ms");
    assert_eq!(format_elapsed(1500), "1.50 s");

    assert_eq!(step_selection(None, 0, true), None);
    assert_eq!(step_selection(None, 3, true), Some(0));
    assert_eq!(step_selection(None, 3, false), Some(2));
    assert_eq!(step_selection(Some(2), 3, true), Some(2));
    assert_eq!(step_selection(Some(0), 3, false), Some(0));
}

#[test]
fn step_selection_by_handles_bounds_and_page_steps() {
    let step = RESULT_PAGE_STEP as isize;
    assert_eq!(step_selection_by(None, 0, step), None);
    assert_eq!(step_selection_by(Some(0), 0, -step), None);

    assert_eq!(step_selection_by(None, 25, step), Some(0));
    assert_eq!(step_selection_by(None, 25, -step), Some(24));

    assert_eq!(step_selection_by(Some(0), 25, step), Some(RESULT_PAGE_STEP));
    assert_eq!(step_selection_by(Some(20), 25, step), Some(24));
    assert_eq!(step_selection_by(Some(15), 25, -step), Some(15 - RESULT_PAGE_STEP));
    assert_eq!(step_selection_by(Some(3), 25, -step), Some(0));

    // Out-of-bounds current index is clamped to the last valid item before stepping.
    assert_eq!(step_selection_by(Some(10), 5, 0), Some(4));
    assert_eq!(step_selection_by(Some(10), 5, 1), Some(4));
    assert_eq!(step_selection_by(Some(10), 5, -1), Some(3));
}

#[test]
fn scan_signature_detects_scope_and_content_changes() {
    let a = ScanSignature {
        content_state: 1,
        byte_len: 100,
        scope: YaraScanScope::FullDocument,
    };
    let b = ScanSignature {
        content_state: 2,
        byte_len: 100,
        scope: YaraScanScope::FullDocument,
    };
    let c = ScanSignature {
        content_state: 1,
        byte_len: 100,
        scope: YaraScanScope::Selection(0..10),
    };
    assert_ne!(a, b);
    assert_ne!(a, c);
}

#[test]
fn yara_state_cache_evicts_oldest_entry() {
    use gpui_kit::{EntityId, Point, point, px};

    let make_state = |elapsed_ms: u64, scroll_y: f32| {
        let mut res = sample_result();
        res.elapsed_ms = elapsed_ms;
        CachedYaraState {
            result: Some(Arc::new(res)),
            scan_signature: None,
            has_scanned: true,
            expanded_rules: HashSet::new(),
            expanded_patterns: HashSet::new(),
            selected_row: None,
            scroll_offset: point(px(0.), px(scroll_y)),
            dismissed_banners: YaraDismissedBanners::default(),
        }
    };

    let mut cache = YaraStateCache::new(2);
    cache.insert(EntityId::from(1u64), make_state(1, -12.0));
    cache.insert(EntityId::from(2u64), make_state(2, -48.0));
    assert_eq!(cache.len(), 2);

    cache.insert(EntityId::from(3u64), make_state(3, 0.0));
    assert_eq!(cache.len(), 2);
    assert!(cache.take(EntityId::from(1u64)).is_none());

    let state2 = cache.take(EntityId::from(2u64)).expect("entry 2 preserved");
    assert_eq!(state2.result.map(|r| r.elapsed_ms), Some(2));
    assert_eq!(state2.scroll_offset, point(px(0.), px(-48.0)));

    let state3 = cache.take(EntityId::from(3u64)).expect("entry 3 preserved");
    assert_eq!(state3.result.map(|r| r.elapsed_ms), Some(3));
    assert_eq!(state3.scroll_offset, Point::default());
    assert_eq!(cache.len(), 0);
}

#[test]
fn test_effective_scan_scope_preserves_preference_semantics() {
    use super::{ScanScopeMode, effective_scan_scope};

    assert_eq!(effective_scan_scope(ScanScopeMode::Full, false), ScanScopeMode::Full);
    assert_eq!(effective_scan_scope(ScanScopeMode::Full, true), ScanScopeMode::Full);
    assert_eq!(effective_scan_scope(ScanScopeMode::Selection, false), ScanScopeMode::Full);
    assert_eq!(effective_scan_scope(ScanScopeMode::Selection, true), ScanScopeMode::Selection);
}

#[test]
fn test_yara_stale_banner_retriggers_on_signature_change() {
    let base_sig = ScanSignature {
        content_state: 1,
        byte_len: 100,
        scope: YaraScanScope::FullDocument,
    };
    let edited_sig = ScanSignature {
        content_state: 2,
        byte_len: 104,
        scope: YaraScanScope::FullDocument,
    };
    let scope_sig = ScanSignature {
        content_state: 2,
        byte_len: 104,
        scope: YaraScanScope::Selection(0..16),
    };

    let mut dismissed = YaraDismissedBanners::default();
    assert_ne!(dismissed.stale_signature.as_ref(), Some(&edited_sig));

    // Dismissing for edited_sig hides banner while signature stays unchanged.
    dismissed.stale_signature = Some(edited_sig.clone());
    assert_eq!(dismissed.stale_signature.as_ref(), Some(&edited_sig));

    // Changing scope or content re-triggers the stale banner.
    assert_ne!(dismissed.stale_signature.as_ref(), Some(&scope_sig));
    assert_ne!(dismissed.stale_signature.as_ref(), Some(&base_sig));
}

#[test]
fn test_stale_banner_hidden_while_scanning() {
    use super::model::should_show_stale_banner;

    let scan_sig = ScanSignature {
        content_state: 1,
        byte_len: 100,
        scope: YaraScanScope::FullDocument,
    };
    let current_sig = ScanSignature {
        content_state: 2,
        byte_len: 120,
        scope: YaraScanScope::FullDocument,
    };

    assert!(should_show_stale_banner(true, false, Some(&scan_sig), Some(&current_sig), None));
    assert!(!should_show_stale_banner(true, true, Some(&scan_sig), Some(&current_sig), None));
}

#[test]
fn test_unscanned_tab_is_not_cached_in_yara_state_cache() {
    use super::model::should_cache_yara_state;

    assert!(!should_cache_yara_state(false, false));
    assert!(should_cache_yara_state(true, false));
    assert!(should_cache_yara_state(false, true));
}

#[test]
fn test_rule_tree_view_cache_reuses_snapshot_until_key_changes() {
    use super::model::{RuleTreeCacheKey, RuleTreeViewCache};
    use crate::core::yara::{FolderToggleState, YaraRuleNode, YaraRuleSelectionState};
    use std::collections::HashSet;
    use std::path::PathBuf;

    let folder_path = PathBuf::from("/rules");
    let file_path = PathBuf::from("/rules/test.yar");
    let tree = vec![YaraRuleNode::Folder {
        name: "rules".to_string(),
        path: folder_path.clone(),
        is_root: true,
        is_missing: false,
        children: vec![YaraRuleNode::File {
            name: "test.yar".to_string(),
            path: file_path.clone(),
            is_root: false,
            is_missing: false,
        }],
    }];
    let selection = YaraRuleSelectionState::default();
    let expanded: HashSet<PathBuf> = [folder_path.clone()].into_iter().collect();
    let key1 = RuleTreeCacheKey {
        registry_revision: 1,
        expanded_version: 1,
        filter_query: String::new(),
    };

    let mut cache = RuleTreeViewCache::default();
    cache.ensure_fresh(key1.clone(), &tree, &selection, &expanded);
    assert_eq!(cache.recompute_count, 1);
    assert_eq!(cache.total_files, 1);
    assert_eq!(cache.enabled_files_count, 1);
    assert_eq!(cache.visible_rows.len(), 2);
    assert_eq!(cache.folder_states.get(&folder_path), Some(&FolderToggleState::AllEnabled { total: 1 }));

    cache.ensure_fresh(key1, &tree, &selection, &expanded);
    assert_eq!(cache.recompute_count, 1);

    let key2 = RuleTreeCacheKey {
        registry_revision: 2,
        expanded_version: 1,
        filter_query: String::new(),
    };
    cache.ensure_fresh(key2, &tree, &selection, &expanded);
    assert_eq!(cache.recompute_count, 2);
}
