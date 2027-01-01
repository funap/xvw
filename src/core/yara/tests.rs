use super::model::{YaraMatchSpan, YaraMetaValue, YaraPatternMatch, YaraRuleMatch, format_match_preview};
use super::tree::collect_descendants;
use super::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn sample_tree() -> Vec<YaraRuleNode> {
    let mut tree = vec![
        YaraRuleNode::Folder {
            name: "rules".to_string(),
            path: PathBuf::from("/rules"),
            is_root: true,
            is_missing: false,
            children: vec![
                YaraRuleNode::File {
                    name: "zeta.yar".to_string(),
                    path: PathBuf::from("/rules/zeta.yar"),
                    is_root: false,
                    is_missing: false,
                },
                YaraRuleNode::Folder {
                    name: "malware".to_string(),
                    path: PathBuf::from("/rules/malware"),
                    is_root: false,
                    is_missing: false,
                    children: vec![
                        YaraRuleNode::File {
                            name: "ransom.yar".to_string(),
                            path: PathBuf::from("/rules/malware/ransom.yar"),
                            is_root: false,
                            is_missing: false,
                        },
                        YaraRuleNode::File {
                            name: "trojan.yara".to_string(),
                            path: PathBuf::from("/rules/malware/trojan.yara"),
                            is_root: false,
                            is_missing: false,
                        },
                    ],
                },
            ],
        },
        YaraRuleNode::File {
            name: "single.yar".to_string(),
            path: PathBuf::from("/single.yar"),
            is_root: true,
            is_missing: false,
        },
    ];
    sort_rule_nodes(&mut tree);
    tree
}

#[test]
fn settings_sanitized_clamps_and_deduplicates() {
    let settings = YaraSettings {
        rule_sources: vec![PathBuf::from(""), PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/a")],
        scan_timeout_secs: 99_999,
        max_matches_per_pattern: 0,
        relaxed_re_syntax: false,
        inject_file_ext_vars: true,
        disk_cache_max_mb: 99_999,
    }
    .sanitized();

    assert_eq!(settings.rule_sources, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    assert_eq!(settings.scan_timeout_secs, MAX_YARA_SCAN_TIMEOUT_SECS);
    assert_eq!(settings.max_matches_per_pattern, 0);
    assert_eq!(settings.disk_cache_max_mb, MAX_YARA_DISK_CACHE_MAX_MB);

    let high = YaraSettings {
        max_matches_per_pattern: MAX_YARA_MAX_MATCHES_PER_PATTERN + 50,
        ..Default::default()
    }
    .sanitized();
    assert_eq!(high.max_matches_per_pattern, MAX_YARA_MAX_MATCHES_PER_PATTERN);
}

#[test]
fn selection_state_inheritance_partial_folder_and_toml_roundtrip() {
    let tree = sample_tree();
    let root_folder = &tree[0];
    let mut state = YaraRuleSelectionState::default();

    assert!(state.is_file_enabled(Path::new("/rules/malware/ransom.yar")));
    assert_eq!(folder_toggle_state(root_folder, &state), FolderToggleState::AllEnabled { total: 3 });
    assert!(folder_toggle_state(root_folder, &state).switch_checked());
    assert!(!folder_toggle_state(root_folder, &state).next_toggle_target());

    // Disable one file -> parent folder becomes Partial.
    state.set_file_enabled(Path::new("/rules/malware/ransom.yar"), false);
    assert!(!state.is_file_enabled(Path::new("/rules/malware/ransom.yar")));
    assert!(state.is_file_enabled(Path::new("/rules/malware/trojan.yara")));
    let partial = folder_toggle_state(root_folder, &state);
    assert_eq!(partial, FolderToggleState::Partial { enabled: 2, total: 3 });
    assert!(partial.switch_checked());
    assert!(!partial.next_toggle_target());

    // Toggle folder OFF clears descendants and disables entire subtree.
    let (desc_files, desc_folders) = collect_descendants(root_folder);
    state.set_folder_enabled(Path::new("/rules"), false, &desc_files, &desc_folders);
    assert!(state.file_states.is_empty());
    let disabled = folder_toggle_state(root_folder, &state);
    assert_eq!(disabled, FolderToggleState::AllDisabled { total: 3 });
    assert!(!disabled.switch_checked());
    assert!(disabled.next_toggle_target());
    assert!(!state.is_file_enabled(Path::new("/rules/malware/trojan.yara")));

    // Enable only one file.
    state.enable_only_file(Path::new("/rules/malware/trojan.yara"), &tree);
    assert_eq!(collect_enabled_files(&tree, &state), vec![PathBuf::from("/rules/malware/trojan.yara")]);

    // TOML round-trip.
    let encoded = state.to_toml_string().expect("serialize selection state");
    let decoded = YaraRuleSelectionState::from_toml_str(&encoded).expect("deserialize selection state");
    assert_eq!(decoded, state);
}

#[test]
fn tree_extension_sorting_and_filter_auto_expands_ancestors() {
    assert!(is_yara_rule_extension(Path::new("test.yar")));
    assert!(is_yara_rule_extension(Path::new("TEST.YARA")));
    assert!(!is_yara_rule_extension(Path::new("notes.txt")));
    assert!(!is_yara_rule_extension(Path::new("noext")));

    let tree = sample_tree();
    // Root folder sorted before root file; subfolder sorted before sibling file.
    assert_eq!(tree[0].name(), "rules");
    assert_eq!(tree[1].name(), "single.yar");
    if let YaraRuleNode::Folder { children, .. } = &tree[0] {
        assert_eq!(children[0].name(), "malware");
        assert_eq!(children[1].name(), "zeta.yar");
    } else {
        panic!("expected folder");
    }

    // Without filter and nothing expanded, only root rows are visible.
    let expanded = HashSet::new();
    let visible = flatten_visible_rule_nodes(&tree, &expanded, "");
    assert_eq!(visible.len(), 2);

    // With filter matching nested file, ancestors auto-expand.
    let filtered = flatten_visible_rule_nodes(&tree, &expanded, "ransom");
    let names: Vec<&str> = filtered.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, vec!["rules", "malware", "ransom.yar"]);
    assert!(filtered[0].is_expanded);
    assert!(filtered[1].is_expanded);
}

#[test]
fn compile_and_scan_text_hex_regex_with_base_offset_and_metadata() {
    let source = YaraSourceInput {
        path: PathBuf::from("test.yar"),
        namespace: "ns_test".to_string(),
        content: r#"
            rule sample_rule : packer demo {
                meta:
                    author = "analyst"
                    score = 42
                    ratio = 1.5
                    active = true
                strings:
                    $txt = "HELLO" ascii
                    $hex = { DE AD BE EF }
                    $re = /id=[0-9]{3}/
                condition:
                    all of them
            }
        "#
        .to_string(),
    };
    let opts = YaraCompileOptions {
        relaxed_re_syntax: true,
        inject_file_ext_vars: false,
        allow_includes: false,
    };
    let bundle = compile_sources(&[source], &opts, None);
    assert_eq!(bundle.compiled_file_count, 1);
    assert_eq!(bundle.skipped_file_count, 0);
    assert!(bundle.diagnostics.is_empty());

    let data = b"..HELLO..\xDE\xAD\xBE\xEF..id=123..";
    let res = scan_compiled(&bundle, data, 0x100, 10, 100, None, None);
    assert!(!res.timed_out);
    assert!(!res.cancelled);
    assert_eq!(res.rules.len(), 1);

    let rule = &res.rules[0];
    assert_eq!(rule.identifier, "sample_rule");
    assert_eq!(rule.namespace, "ns_test");
    assert_eq!(rule.source_path, Some(PathBuf::from("test.yar")));
    assert_eq!(rule.tags, vec!["packer", "demo"]);
    assert_eq!(rule.metadata.len(), 4);
    assert_eq!(rule.metadata[0], ("author".to_string(), YaraMetaValue::String("analyst".to_string())));
    assert_eq!(rule.metadata[1], ("score".to_string(), YaraMetaValue::Integer(42)));
    assert_eq!(rule.metadata[2], ("ratio".to_string(), YaraMetaValue::Float(1.5)));
    assert_eq!(rule.metadata[3], ("active".to_string(), YaraMetaValue::Bool(true)));

    assert_eq!(rule.patterns.len(), 3);
    assert_eq!(rule.patterns[0].identifier, "$txt");
    assert_eq!(rule.patterns[0].matches[0].offset, 0x102);
    assert_eq!(rule.patterns[0].matches[0].len, 5);
    assert_eq!(rule.patterns[0].matches[0].preview, "HELLO");

    assert_eq!(rule.patterns[1].identifier, "$hex");
    assert_eq!(rule.patterns[1].matches[0].offset, 0x109);
    assert_eq!(rule.patterns[1].matches[0].len, 4);
    assert_eq!(rule.patterns[1].matches[0].preview, "DE AD BE EF");

    assert_eq!(rule.patterns[2].identifier, "$re");
    assert_eq!(rule.patterns[2].matches[0].offset, 0x10F);
    assert_eq!(rule.patterns[2].matches[0].len, 6);
    assert_eq!(rule.patterns[2].matches[0].preview, "id=123");
}

#[test]
fn condition_only_rule_is_reported_with_zero_patterns() {
    let source = YaraSourceInput {
        path: PathBuf::from("cond.yar"),
        namespace: "ns_cond".to_string(),
        content: "rule size_check { condition: filesize > 3 }".to_string(),
    };
    let bundle = compile_sources(&[source], &YaraCompileOptions::default(), None);
    let res = scan_compiled(&bundle, b"abcd", 0, 10, 100, None, None);
    assert_eq!(res.rules.len(), 1);
    assert_eq!(res.rules[0].identifier, "size_check");
    assert!(res.rules[0].patterns.is_empty());
    assert_eq!(res.rules[0].total_matches(), 0);
    assert_eq!(res.rules[0].first_offset(), None);
}

#[test]
fn namespace_isolation_allows_duplicate_rule_names() {
    let s1 = YaraSourceInput {
        path: PathBuf::from("a.yar"),
        namespace: "ns_a".to_string(),
        content: r#"rule dup_name { strings: $a = "AAA" condition: $a }"#.to_string(),
    };
    let s2 = YaraSourceInput {
        path: PathBuf::from("b.yar"),
        namespace: "ns_b".to_string(),
        content: r#"rule dup_name { strings: $b = "BBB" condition: $b }"#.to_string(),
    };
    let bundle = compile_sources(&[s1, s2], &YaraCompileOptions::default(), None);
    assert_eq!(bundle.compiled_file_count, 2);
    assert_eq!(bundle.skipped_file_count, 0);

    let res = scan_compiled(&bundle, b"__AAA__BBB__", 0, 10, 100, None, None);
    assert_eq!(res.rules.len(), 2);
}

#[test]
fn partial_compilation_skips_broken_file_and_keeps_valid_rules() {
    let bad = YaraSourceInput {
        path: PathBuf::from("broken.yar"),
        namespace: "ns_bad".to_string(),
        content: "rule broken { condition: @@@ }".to_string(),
    };
    let good = YaraSourceInput {
        path: PathBuf::from("good.yar"),
        namespace: "ns_good".to_string(),
        content: r#"rule valid_rule { strings: $s = "OK" condition: $s }"#.to_string(),
    };
    let bundle = compile_sources(&[bad, good], &YaraCompileOptions::default(), None);
    assert_eq!(bundle.compiled_file_count, 1);
    assert_eq!(bundle.skipped_file_count, 1);
    assert!(
        bundle
            .diagnostics
            .iter()
            .any(|d| d.path == Path::new("broken.yar") && d.severity == YaraDiagnosticSeverity::Error)
    );

    let res = scan_compiled(&bundle, b"RESULT=OK", 0, 10, 100, None, None);
    assert_eq!(res.rules.len(), 1);
    assert_eq!(res.rules[0].identifier, "valid_rule");
}

#[test]
fn external_vars_and_max_matches_truncation_work() {
    let source = YaraSourceInput {
        path: PathBuf::from("vars.yar"),
        namespace: "ns_vars".to_string(),
        content: r#"
            rule ext_and_cap {
                strings:
                    $a = "AA"
                condition:
                    filename == "sample.bin" and extension == ".bin" and #a >= 3
            }
        "#
        .to_string(),
    };
    let bundle = compile_sources(&[source], &YaraCompileOptions::default(), None);
    assert_eq!(bundle.compiled_file_count, 1);

    let vars = YaraExternalVars::from_document_path(Path::new("/tmp/sample.bin"));
    let res = scan_compiled(&bundle, b"AA AA AA AA AA", 0, 10, 3, Some(&vars), None);
    assert_eq!(res.rules.len(), 1);
    assert_eq!(res.rules[0].patterns[0].matches.len(), 3);
    assert!(res.rules[0].patterns[0].truncated);
    assert!(res.has_truncated_patterns());

    let unlimited = scan_compiled(&bundle, b"AA AA AA AA AA", 0, 10, 0, Some(&vars), None);
    assert_eq!(unlimited.rules.len(), 1);
    assert_eq!(unlimited.rules[0].patterns[0].matches.len(), 5);
    assert!(!unlimited.rules[0].patterns[0].truncated);
    assert!(!unlimited.has_truncated_patterns());
}

#[test]
fn filter_and_sort_rules_orders_correctly() {
    let rules = vec![
        YaraRuleMatch {
            identifier: "zeta".to_string(),
            namespace: "ns1".to_string(),
            source_path: None,
            tags: vec!["crypto".to_string()],
            metadata: vec![("author".to_string(), YaraMetaValue::String("alice".to_string()))],
            patterns: vec![YaraPatternMatch {
                identifier: "$k".to_string(),
                matches: vec![
                    YaraMatchSpan {
                        offset: 50,
                        len: 2,
                        preview: "AA".to_string(),
                    },
                    YaraMatchSpan {
                        offset: 60,
                        len: 2,
                        preview: "AA".to_string(),
                    },
                ],
                truncated: false,
            }],
        },
        YaraRuleMatch {
            identifier: "alpha".to_string(),
            namespace: "ns2".to_string(),
            source_path: None,
            tags: vec![],
            metadata: vec![],
            patterns: vec![YaraPatternMatch {
                identifier: "$x".to_string(),
                matches: vec![YaraMatchSpan {
                    offset: 10,
                    len: 2,
                    preview: "BB".to_string(),
                }],
                truncated: false,
            }],
        },
        YaraRuleMatch {
            identifier: "cond_only".to_string(),
            namespace: "ns3".to_string(),
            source_path: None,
            tags: vec![],
            metadata: vec![],
            patterns: vec![],
        },
    ];

    assert_eq!(filter_and_sort_rules(&rules, "", YaraResultSort::RuleName), vec![1, 2, 0]);
    assert_eq!(filter_and_sort_rules(&rules, "", YaraResultSort::MatchCount), vec![0, 1, 2]);
    assert_eq!(filter_and_sort_rules(&rules, "", YaraResultSort::FirstOffset), vec![1, 0, 2]);
    assert_eq!(filter_and_sort_rules(&rules, "crypto alice", YaraResultSort::RuleName), vec![0]);
    assert_eq!(filter_and_sort_rules(&rules, "$x", YaraResultSort::RuleName), vec![1]);
}

#[test]
fn format_match_preview_is_utf8_safe() {
    let jp = "あいうえお日本語🚀".as_bytes();
    let preview = format_match_preview(jp, 4);
    assert_eq!(preview, "あいうえ…");

    let bin = &[0x00, 0xFF, 0x4D, 0x5A, 0x90];
    let hex_preview = format_match_preview(bin, 8);
    assert_eq!(hex_preview, "00 FF 4D…");

    let ctrl = b"A\r\n\t\x00B";
    assert_eq!(format_match_preview(ctrl, 32), "A\\r\\n\\t\\0B");
}

#[test]
fn compiled_bundle_cache_bytes_roundtrip_preserves_scan_and_diagnostics() {
    let valid_path = PathBuf::from("/rules/valid.yar");
    let broken_path = PathBuf::from("/rules/broken.yar");
    let sources = vec![
        YaraSourceInput {
            path: valid_path.clone(),
            namespace: "valid_ns".to_string(),
            content: r#"rule hit_rule { strings: $a = "MAGIC" condition: $a }"#.to_string(),
        },
        YaraSourceInput {
            path: broken_path.clone(),
            namespace: "broken_ns".to_string(),
            content: "rule broken { condition: unknown_ident }".to_string(),
        },
    ];
    let options = YaraCompileOptions::default();
    let original = compile_sources(&sources, &options, None);
    assert!(original.has_rules());
    assert_eq!(original.compiled_file_count, 1);
    assert_eq!(original.skipped_file_count, 1);
    assert!(!original.diagnostics.is_empty());

    let encoded = original.to_cache_bytes().expect("serialize compiled bundle");
    let restored = CompiledYaraBundle::from_cache_bytes(&encoded).expect("deserialize compiled bundle");

    assert_eq!(restored.compiled_file_count, original.compiled_file_count);
    assert_eq!(restored.skipped_file_count, original.skipped_file_count);
    assert_eq!(restored.diagnostics, original.diagnostics);
    assert_eq!(restored.source_path_for_namespace("valid_ns"), Some(&valid_path));
    assert_eq!(restored.source_path_for_namespace("broken_ns"), Some(&broken_path));

    let res = scan_compiled(&restored, b"__MAGIC__", 16, 10, 100, None, None);
    assert_eq!(res.rules.len(), 1);
    assert_eq!(res.rules[0].identifier, "hit_rule");
    assert_eq!(res.rules[0].source_path.as_ref(), Some(&valid_path));
    assert_eq!(res.rules[0].patterns[0].matches[0].offset, 18);
    assert_eq!(res.compiled_file_count, 1);
    assert_eq!(res.skipped_file_count, 1);
    assert_eq!(res.diagnostics, original.diagnostics);
}

#[test]
fn compiled_bundle_cache_bytes_rejects_empty_and_corrupted_payloads() {
    let empty = CompiledYaraBundle::empty(Vec::new(), 0);
    assert!(matches!(empty.to_cache_bytes(), Err(YaraBundleCacheError::NoCompiledRules)));

    let sources = vec![YaraSourceInput {
        path: PathBuf::from("/rules/ok.yar"),
        namespace: "ok_ns".to_string(),
        content: r#"rule ok { strings: $a = "OK" condition: $a }"#.to_string(),
    }];
    let bundle = compile_sources(&sources, &YaraCompileOptions::default(), None);
    let encoded = bundle.to_cache_bytes().expect("serialize compiled bundle");

    let mut bad_magic = encoded.clone();
    bad_magic[0] ^= 0xFF;
    assert!(matches!(
        CompiledYaraBundle::from_cache_bytes(&bad_magic),
        Err(YaraBundleCacheError::InvalidHeader)
    ));

    let mut bad_version = encoded.clone();
    bad_version[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert!(matches!(
        CompiledYaraBundle::from_cache_bytes(&bad_version),
        Err(YaraBundleCacheError::UnsupportedVersion { expected: 1, actual: 99 })
    ));

    let mut tampered = encoded;
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(matches!(
        CompiledYaraBundle::from_cache_bytes(&tampered),
        Err(YaraBundleCacheError::ChecksumMismatch)
    ));
}

#[test]
fn format_yara_cache_size_formats_units() {
    assert_eq!(format_yara_cache_size(0), "0 B");
    assert_eq!(format_yara_cache_size(512), "512 B");
    assert_eq!(format_yara_cache_size(1_536), "1.5 KB");
    assert_eq!(format_yara_cache_size(2 * 1024 * 1024), "2.00 MB");
    assert_eq!(format_yara_cache_size(3 * 1024 * 1024 * 1024), "3.00 GB");
}
