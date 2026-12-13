// Port of funap/fuzzy-matcher (https://github.com/funap/fuzzy-matcher)
// MIT License - Copyright (c) 2019-2026 funap

/// Scoring constants ported from funap/fuzzy-matcher.
pub mod scoring {
    pub const CHARACTER_MATCH_BONUS: i32 = 1;
    pub const SAME_CASE_BONUS: i32 = 1;
    pub const FIRST_LETTER_BONUS: i32 = 8;
    pub const CONSECUTIVE_MATCH_BONUS: i32 = 5;
    pub const START_OF_EXTENSION_BONUS: i32 = 3;
    pub const CAMEL_CASE_BONUS: i32 = 4;
    pub const SEPARATOR_BONUS: i32 = 4;
    pub const DIRECTORY_SEPARATOR_BONUS: i32 = 5;
}

#[inline]
fn char_equal_case_insensitive(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(&b);
    }
    a.to_lowercase().eq(b.to_lowercase())
}

#[inline]
fn calculate_score(pattern_char: char, target_chars: &[char], target_index: usize, matches_sequence_length: i32) -> i32 {
    let target_char = target_chars[target_index];
    if !char_equal_case_insensitive(pattern_char, target_char) {
        return 0;
    }

    let mut score = scoring::CHARACTER_MATCH_BONUS;

    if matches_sequence_length > 0 {
        score += matches_sequence_length * scoring::CONSECUTIVE_MATCH_BONUS;
    }

    if pattern_char == target_char {
        score += scoring::SAME_CASE_BONUS;
    }

    if target_index == 0 {
        score += scoring::FIRST_LETTER_BONUS;
    } else {
        match target_chars[target_index - 1] {
            '\\' | '/' => {
                score += scoring::DIRECTORY_SEPARATOR_BONUS;
            }
            ' ' | '_' => {
                score += scoring::SEPARATOR_BONUS;
            }
            '.' => {
                score += scoring::START_OF_EXTENSION_BONUS;
            }
            prev => {
                if prev.is_lowercase() && target_char.is_uppercase() {
                    score += scoring::CAMEL_CASE_BONUS;
                }
            }
        }
    }

    score
}

/// Dynamic programming fuzzy string matcher ported from C++ library `funap/fuzzy-matcher`.
#[derive(Debug, Clone, Default)]
pub struct FuzzyMatcher {
    pattern: Vec<char>,
    score_matrix: Vec<i32>,
    match_matrix: Vec<i32>,
}

impl FuzzyMatcher {
    /// Creates a new `FuzzyMatcher` with the specified search pattern.
    pub fn new(pattern: &str) -> Self {
        Self {
            pattern: pattern.chars().collect(),
            score_matrix: Vec::new(),
            match_matrix: Vec::new(),
        }
    }

    /// Updates the pattern used by this matcher.
    #[allow(dead_code)]
    pub fn set_pattern(&mut self, pattern: &str) {
        self.pattern.clear();
        self.pattern.extend(pattern.chars());
    }

    /// Returns the length of the pattern in characters.
    #[allow(dead_code)]
    pub fn pattern_len(&self) -> usize {
        self.pattern.len()
    }

    /// Evaluates `target` against the pattern and returns the match score if matched.
    #[allow(dead_code)]
    pub fn score_match(&mut self, target: &str) -> Option<i32> {
        self.score_match_with_positions(target).map(|(score, _)| score)
    }

    /// Evaluates `target` against the pattern and returns the match score and
    /// matched UTF-8 byte offsets if matched.
    pub fn score_match_with_positions(&mut self, target: &str) -> Option<(i32, Vec<usize>)> {
        if self.pattern.is_empty() || target.is_empty() {
            return None;
        }

        let target_chars: Vec<char> = target.chars().collect();
        let pattern_len = self.pattern.len();
        let target_len = target_chars.len();

        if pattern_len > target_len {
            return None;
        }

        let matrix_size = pattern_len * target_len;
        self.score_matrix.clear();
        self.score_matrix.resize(matrix_size, 0);
        self.match_matrix.clear();
        self.match_matrix.resize(matrix_size, 0);

        for pattern_index in 0..pattern_len {
            let pattern_is_first = pattern_index == 0;
            let pattern_offset = pattern_index * target_len;
            let prev_pattern_offset = if pattern_is_first { 0 } else { pattern_offset - target_len };

            for target_index in 0..target_len {
                let target_is_first = target_index == 0;
                let current_index = pattern_offset + target_index;
                let left_index = if target_is_first { 0 } else { current_index - 1 };
                let diag_index = if pattern_is_first || target_is_first {
                    0
                } else {
                    prev_pattern_offset + (target_index - 1)
                };

                let left_score = if target_is_first { 0 } else { self.score_matrix[left_index] };
                let diag_score = if pattern_is_first || target_is_first {
                    0
                } else {
                    self.score_matrix[diag_index]
                };
                let matches_sequence_length = if pattern_is_first || target_is_first {
                    0
                } else {
                    self.match_matrix[diag_index]
                };

                let score = if diag_score == 0 && !pattern_is_first {
                    0
                } else {
                    calculate_score(self.pattern[pattern_index], &target_chars, target_index, matches_sequence_length)
                };

                if score > 0 && left_score <= diag_score + score {
                    self.match_matrix[current_index] = matches_sequence_length + 1;
                    self.score_matrix[current_index] = diag_score + score;
                } else {
                    self.match_matrix[current_index] = 0;
                    self.score_matrix[current_index] = left_score;
                }
            }
        }

        let result = self.score_matrix[matrix_size - 1];
        if result <= 0 {
            return None;
        }

        // Restore match positions from bottom-right back to top-left
        let mut char_positions = Vec::with_capacity(pattern_len);
        let mut pattern_idx = pattern_len - 1;
        let mut target_idx = target_len - 1;

        loop {
            let current_index = pattern_idx * target_len + target_idx;
            let m = self.match_matrix[current_index];

            if m == 0 {
                if target_idx > 0 {
                    target_idx -= 1;
                } else {
                    break;
                }
            } else {
                char_positions.push(target_idx);
                if pattern_idx > 0 && target_idx > 0 {
                    pattern_idx -= 1;
                    target_idx -= 1;
                } else {
                    break;
                }
            }
        }
        char_positions.reverse();

        // Map character positions back to UTF-8 byte offsets
        let mut byte_offsets = Vec::with_capacity(target_len);
        for (offset, _) in target.char_indices() {
            byte_offsets.push(offset);
        }

        let byte_positions: Vec<usize> = char_positions.into_iter().filter_map(|pos| byte_offsets.get(pos).copied()).collect();

        Some((result, byte_positions))
    }
}

/// Convenience function that performs a one-off fuzzy match.
#[allow(dead_code)]
pub fn fuzzy_match(pattern: &str, target: &str) -> Option<(i32, Vec<usize>)> {
    let mut matcher = FuzzyMatcher::new(pattern);
    matcher.score_match_with_positions(target)
}

/// Score thresholds modeled after VS Code's `fuzzyScorer.ts`.
///
/// Guarantees a strict ranking hierarchy:
/// 1. Case-insensitive prefix matches on the label (`>= LABEL_PREFIX_SCORE_THRESHOLD`)
/// 2. Non-prefix fuzzy matches on the label alone (`>= LABEL_SCORE_THRESHOLD`)
/// 3. Matches spanning or hitting only the description/folder path (`< LABEL_SCORE_THRESHOLD`)
pub const LABEL_PREFIX_SCORE_THRESHOLD: i32 = 1 << 21;
pub const LABEL_SCORE_THRESHOLD: i32 = 1 << 20;

/// Normalizes Windows backslashes to forward slashes without changing UTF-8 byte lengths or offsets.
fn normalize_path_separators(input: &str) -> String {
    input.replace('\\', "/")
}

/// Checks whether `target` starts with `query` case-insensitively and returns the
/// matched UTF-8 byte offsets in `target`.
fn matches_prefix(query: &str, target: &str) -> Option<Vec<usize>> {
    if query.is_empty() || target.is_empty() {
        return None;
    }

    let mut positions = Vec::new();
    let mut target_iter = target.char_indices();
    for q_ch in query.chars() {
        let (byte_offset, t_ch) = target_iter.next()?;
        if !char_equal_case_insensitive(q_ch, t_ch) {
            return None;
        }
        positions.push(byte_offset);
    }

    Some(positions)
}

/// A single whitespace-delimited query term within a [`PreparedQuery`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedQueryPiece {
    /// Query term with path separators normalized to `/`.
    pub normalized: String,
    /// Number of Unicode scalar values in `normalized`.
    char_len: usize,
    /// Whether this term contains a path separator (`/` or `\`).
    pub contains_path_separator: bool,
}

/// Pre-parsed query for VS Code-style item and path fuzzy scoring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedQuery {
    /// Original trimmed query string.
    pub original: String,
    /// Query with path separators normalized to `/`.
    pub normalized: String,
    /// Whether any part of the query contains a path separator (`/` or `\`).
    pub contains_path_separator: bool,
    /// Whitespace-separated query terms (all terms must match).
    pub pieces: Vec<PreparedQueryPiece>,
}

impl PreparedQuery {
    /// Parses a raw user query into normalized single- or multi-term pieces.
    pub fn new(query: &str) -> Self {
        let trimmed = query.trim();
        let normalized = normalize_path_separators(trimmed);
        let contains_path_separator = normalized.contains('/');
        let pieces = trimmed
            .split_whitespace()
            .map(|piece| {
                let piece_norm = normalize_path_separators(piece);
                let piece_has_sep = piece_norm.contains('/');
                let char_len = piece_norm.chars().count();
                PreparedQueryPiece {
                    normalized: piece_norm,
                    char_len,
                    contains_path_separator: piece_has_sep,
                }
            })
            .collect();

        Self {
            original: trimmed.to_string(),
            normalized,
            contains_path_separator,
            pieces,
        }
    }

    /// Returns `true` when the trimmed query has no searchable terms.
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
}

/// Result of scoring an item's `label` (e.g. file name) and optional `description`
/// (e.g. parent folder path) against a [`PreparedQuery`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemScore {
    /// Combined match score (higher is better).
    pub score: i32,
    /// Sorted, deduplicated UTF-8 byte offsets matched in `label`.
    pub label_matches: Vec<usize>,
    /// Sorted, deduplicated UTF-8 byte offsets matched in `description`.
    pub description_matches: Vec<usize>,
}

/// Reusable scorer for VS Code-style fuzzy matching over `(label, description)` items.
///
/// Reuses the underlying [`FuzzyMatcher`] DP buffers across candidates.
#[derive(Debug, Clone, Default)]
pub struct ItemFuzzyScorer {
    matcher: FuzzyMatcher,
}

impl ItemFuzzyScorer {
    /// Creates a new reusable item scorer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Scores an item with `label` (such as a file name) and optional `description`
    /// (such as a parent directory path) against a [`PreparedQuery`], modeled after
    /// VS Code's `doScoreItemFuzzy` algorithm.
    ///
    /// - For multi-term (space-separated) queries, every term must match; scores are summed
    ///   and match highlights are merged, sorted, and deduplicated.
    /// - For a term without path separators, the label alone is tried first. If it matches,
    ///   it receives `LABEL_PREFIX_SCORE_THRESHOLD` (plus a shortness boost) for prefix matches
    ///   or `LABEL_SCORE_THRESHOLD` for non-prefix matches.
    /// - When a term contains a path separator (`/` or `\`) or does not match the label alone,
    ///   scoring falls back to matching against `"{description}/{label}"` (when `is_path` is `true`)
    ///   or `"{description} {label}"` (when `is_path` is `false`), returning the raw fuzzy score
    ///   (`< LABEL_SCORE_THRESHOLD`) and splitting matched byte offsets back onto `description`
    ///   and `label`.
    pub fn score_item(&mut self, label: &str, description: Option<&str>, query: &PreparedQuery, is_path: bool) -> Option<ItemScore> {
        if query.pieces.is_empty() || label.is_empty() {
            return None;
        }

        let description = description.filter(|d| !d.is_empty());

        if query.pieces.len() == 1 {
            return self.score_single_piece(label, description, &query.pieces[0], is_path);
        }

        let mut total_score: i32 = 0;
        let mut total_label_matches = Vec::new();
        let mut total_description_matches = Vec::new();

        for piece in &query.pieces {
            let piece_score = self.score_single_piece(label, description, piece, is_path)?;
            total_score = total_score.saturating_add(piece_score.score);
            total_label_matches.extend(piece_score.label_matches);
            total_description_matches.extend(piece_score.description_matches);
        }

        total_label_matches.sort_unstable();
        total_label_matches.dedup();
        total_description_matches.sort_unstable();
        total_description_matches.dedup();

        Some(ItemScore {
            score: total_score,
            label_matches: total_label_matches,
            description_matches: total_description_matches,
        })
    }

    fn score_single_piece(&mut self, label: &str, description: Option<&str>, piece: &PreparedQueryPiece, is_path: bool) -> Option<ItemScore> {
        let prefer_label_matches = !piece.contains_path_separator;

        // Prefer matching the label alone unless the query explicitly contains a path separator
        // (or there is no description to match against).
        if prefer_label_matches || description.is_none() {
            self.matcher.set_pattern(&piece.normalized);
            if let Some((label_score, label_positions)) = self.matcher.score_match_with_positions(label) {
                if let Some(prefix_positions) = matches_prefix(&piece.normalized, label) {
                    let label_char_len = label.chars().count().max(1);
                    let prefix_length_boost = ((piece.char_len as f64 / label_char_len as f64) * 100.0).round() as i32;
                    let base_score = LABEL_PREFIX_SCORE_THRESHOLD.saturating_add(prefix_length_boost);
                    return Some(ItemScore {
                        score: base_score.saturating_add(label_score),
                        label_matches: prefix_positions,
                        description_matches: Vec::new(),
                    });
                }

                return Some(ItemScore {
                    score: LABEL_SCORE_THRESHOLD.saturating_add(label_score),
                    label_matches: label_positions,
                    description_matches: Vec::new(),
                });
            }
        }

        // Fall back to matching against description + separator + label.
        if let Some(desc) = description {
            let (combined, desc_len, prefix_len) = if is_path {
                let norm_desc = normalize_path_separators(desc);
                let needs_sep = !norm_desc.ends_with('/');
                let desc_len = norm_desc.len();
                let prefix_len = if needs_sep { desc_len + 1 } else { desc_len };
                let mut combined = String::with_capacity(prefix_len + label.len());
                combined.push_str(&norm_desc);
                if needs_sep {
                    combined.push('/');
                }
                combined.push_str(label);
                (combined, desc_len, prefix_len)
            } else {
                let desc_len = desc.len();
                let prefix_len = desc_len + 1;
                let mut combined = String::with_capacity(prefix_len + label.len());
                combined.push_str(desc);
                combined.push(' ');
                combined.push_str(label);
                (combined, desc_len, prefix_len)
            };

            self.matcher.set_pattern(&piece.normalized);
            if let Some((combined_score, combined_positions)) = self.matcher.score_match_with_positions(&combined) {
                let mut description_matches = Vec::new();
                let mut label_matches = Vec::new();

                for pos in combined_positions {
                    if pos < desc_len {
                        description_matches.push(pos);
                    } else if pos >= prefix_len {
                        label_matches.push(pos - prefix_len);
                    }
                }

                return Some(ItemScore {
                    score: combined_score,
                    label_matches,
                    description_matches,
                });
            }
        }

        None
    }
}

/// Convenience function for one-off VS Code-style item scoring.
#[allow(dead_code)]
pub fn score_item_fuzzy(label: &str, description: Option<&str>, query: &str, is_path: bool) -> Option<ItemScore> {
    let prepared = PreparedQuery::new(query);
    let mut scorer = ItemFuzzyScorer::new();
    scorer.score_item(label, description, &prepared, is_path)
}

/// Sort key for deterministic VS Code-style ranking of scored items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoredItemKey<'a> {
    pub score: i32,
    pub has_label_match: bool,
    pub label: &'a str,
    pub description: &'a str,
}

/// Deterministic VS Code-style comparator for two scored items (descending by rank).
///
/// Tie-breaking order when scores are equal:
/// 1. Higher score first
/// 2. Items that matched the label over description-only matches
/// 3. Shorter label (character count)
/// 4. Shorter description (character count)
/// 5. Case-insensitive lexicographical order by label, then description
pub fn compare_scored_items(a: &ScoredItemKey<'_>, b: &ScoredItemKey<'_>) -> std::cmp::Ordering {
    b.score
        .cmp(&a.score)
        .then_with(|| b.has_label_match.cmp(&a.has_label_match))
        .then_with(|| a.label.chars().count().cmp(&b.label.chars().count()))
        .then_with(|| a.description.chars().count().cmp(&b.description.chars().count()))
        .then_with(|| cmp_case_insensitive(a.label, b.label))
        .then_with(|| cmp_case_insensitive(a.description, b.description))
        .then_with(|| a.label.cmp(b.label))
        .then_with(|| a.description.cmp(b.description))
}

fn cmp_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_chars = a.chars().flat_map(char::to_lowercase);
    let mut b_chars = b.chars().flat_map(char::to_lowercase);
    loop {
        match (a_chars.next(), b_chars.next()) {
            (Some(ca), Some(cb)) => match ca.cmp(&cb) {
                std::cmp::Ordering::Equal => continue,
                ord => return ord,
            },
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_matching() {
        let mut matcher = FuzzyMatcher::new("abc");

        // Exact match
        let (score, pos) = matcher.score_match_with_positions("abc").expect("match expected");
        assert!(score > 0);
        assert_eq!(pos, vec![0, 1, 2]);

        // Partial match
        let (score, pos) = matcher.score_match_with_positions("xaxbxc").expect("match expected");
        assert!(score > 0);
        assert_eq!(pos, vec![1, 3, 5]);
    }

    #[test]
    fn test_case_insensitive_matching() {
        let mut matcher = FuzzyMatcher::new("abc");
        assert!(matcher.score_match("ABC").unwrap() > 0);
        assert!(matcher.score_match("aBc").unwrap() > 0);
    }

    #[test]
    fn test_bonus_scoring() {
        // First letter bonus
        let mut matcher_a = FuzzyMatcher::new("a");
        let score_start = matcher_a.score_match("abc").unwrap();
        let score_mid = matcher_a.score_match("bac").unwrap();
        assert!(score_start > score_mid);

        // Camel case bonus
        let mut matcher_c = FuzzyMatcher::new("c");
        let score_camel = matcher_c.score_match("testCase").unwrap();
        let score_normal = matcher_c.score_match("testcase").unwrap();
        assert!(score_camel > score_normal);
    }

    #[test]
    fn test_edge_cases() {
        let mut matcher_empty = FuzzyMatcher::new("");
        assert!(matcher_empty.score_match("test").is_none());

        let mut matcher_test = FuzzyMatcher::new("test");
        assert!(matcher_test.score_match("").is_none());

        let mut matcher_toolong = FuzzyMatcher::new("toolong");
        assert!(matcher_toolong.score_match("short").is_none());
    }

    #[test]
    fn test_separator_bonus() {
        let mut matcher_f = FuzzyMatcher::new("f");
        let score_sep_bs = matcher_f.score_match("test\\file").unwrap();
        let score_normal = matcher_f.score_match("testfile").unwrap();
        assert!(score_sep_bs > score_normal);

        let score_sep_slash = matcher_f.score_match("test/file").unwrap();
        assert!(score_sep_slash > score_normal);

        let mut matcher_t = FuzzyMatcher::new("t");
        let score_sep_us = matcher_t.score_match("some_test").unwrap();
        let score_normal_t = matcher_t.score_match("sometest").unwrap();
        assert!(score_sep_us > score_normal_t);
    }

    #[test]
    fn test_consecutive_matches() {
        let mut matcher = FuzzyMatcher::new("abc");
        let score_consecutive = matcher.score_match("abc").unwrap();
        let score_non_consecutive = matcher.score_match("axbxc").unwrap();
        assert!(score_consecutive > score_non_consecutive);
    }

    #[test]
    fn test_utf8_japanese_matching() {
        let mut matcher = FuzzyMatcher::new("てすと");
        let (score, pos) = matcher.score_match_with_positions("あていすうと").expect("japanese match");
        assert!(score > 0);
        // て: byte 3, す: byte 9, と: byte 15
        assert_eq!(pos, vec![3, 9, 15]);
    }

    #[test]
    fn test_scenario_acronym_fmt() {
        let mut matcher = FuzzyMatcher::new("fmt");

        let s1 = matcher.score_match("file_management_tool.cpp").unwrap();
        let s2 = matcher.score_match("FastMessageThread.cpp").unwrap();
        let s3 = matcher.score_match("format_table.cpp").unwrap();

        assert_eq!(s1, 22);
        assert_eq!(s2, 19);
        assert_eq!(s3, 18);
        assert!(s1 > s2 && s2 > s3);
    }

    #[test]
    fn test_scenario_consecutive_str() {
        let mut matcher = FuzzyMatcher::new("str");

        let s1 = matcher.score_match("StringStream.cpp").unwrap();
        let s2 = matcher.score_match("parse_structure.cpp").unwrap();
        let s3 = matcher.score_match("system_trace.cpp").unwrap();

        assert_eq!(s1, 28);
        assert_eq!(s2, 25);
        assert_eq!(s3, 23);
        assert!(s1 > s2 && s2 > s3);
    }

    #[test]
    fn test_scenario_optimal_boundary_latest_tests() {
        let mut matcher = FuzzyMatcher::new("test");
        let (score, pos) = matcher.score_match_with_positions("latest_tests").unwrap();

        // Should prefer `_[test]s` (indices 7, 8, 9, 10) with boundary bonus (42 pts) over `la[test]` (38 pts)
        assert_eq!(score, 42);
        assert_eq!(pos, vec![7, 8, 9, 10]);
    }

    #[test]
    fn test_item_score_hierarchy_prefix_over_label_over_folder() {
        let prefix = score_item_fuzzy("dialogs.rs", Some("src/ui"), "dialogs", true).expect("prefix match");
        let non_prefix = score_item_fuzzy("my_dialogs.rs", Some("src/ui"), "dialogs", true).expect("non-prefix label match");
        // Folder starts right at index 0, yet must still score below a non-prefix filename match.
        let folder_only = score_item_fuzzy("helper.rs", Some("dialogs"), "dialogs", true).expect("folder-only match");

        assert!(prefix.score >= LABEL_PREFIX_SCORE_THRESHOLD);
        assert!(non_prefix.score >= LABEL_SCORE_THRESHOLD && non_prefix.score < LABEL_PREFIX_SCORE_THRESHOLD);
        assert!(folder_only.score < LABEL_SCORE_THRESHOLD);
        assert!(prefix.score > non_prefix.score);
        assert!(non_prefix.score > folder_only.score);

        // Label matches should not highlight the description.
        assert_eq!(prefix.label_matches, vec![0, 1, 2, 3, 4, 5, 6]);
        assert!(prefix.description_matches.is_empty());
        assert!(!non_prefix.label_matches.is_empty());
        assert!(non_prefix.description_matches.is_empty());

        // Folder-only match highlights only the description.
        assert!(folder_only.label_matches.is_empty());
        assert_eq!(folder_only.description_matches, vec![0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn test_item_score_shorter_prefix_label_ranks_higher() {
        let short = score_item_fuzzy("mod.rs", Some("src/ui"), "mod", true).unwrap();
        let long = score_item_fuzzy("modal_dialog.rs", Some("src/ui"), "mod", true).unwrap();

        assert!(short.score > long.score);
    }

    #[test]
    fn test_item_score_path_separator_matches_across_folder_and_filename() {
        let res = score_item_fuzzy("quick_open_modal.rs", Some("src/ui/dialogs"), "dialogs/quick", true).expect("path match");

        // "dialogs" starts at byte 7 in "src/ui/dialogs", "quick" starts at byte 0 in "quick_open_modal.rs".
        assert_eq!(res.description_matches, vec![7, 8, 9, 10, 11, 12, 13]);
        assert_eq!(res.label_matches, vec![0, 1, 2, 3, 4]);
        assert!(res.score < LABEL_SCORE_THRESHOLD);

        // Windows-style backslashes in either query or description work identically.
        let win_query = score_item_fuzzy("quick_open_modal.rs", Some("src/ui/dialogs"), r"dialogs\quick", true).expect("backslash query");
        assert_eq!(win_query, res);

        let win_desc = score_item_fuzzy("quick_open_modal.rs", Some(r"src\ui\dialogs"), "dialogs/quick", true).expect("backslash desc");
        assert_eq!(win_desc, res);
    }

    #[test]
    fn test_item_score_multipart_space_separated_query() {
        // Folder + filename in either order.
        let forward = score_item_fuzzy("config.bin", Some("alpha/env"), "alpha config", true).expect("forward match");
        let reversed = score_item_fuzzy("config.bin", Some("alpha/env"), "config alpha", true).expect("reversed match");

        assert_eq!(forward.score, reversed.score);
        assert_eq!(forward.description_matches, vec![0, 1, 2, 3, 4]);
        assert_eq!(forward.label_matches, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(reversed.description_matches, forward.description_matches);
        assert_eq!(reversed.label_matches, forward.label_matches);

        // All terms must match.
        assert!(score_item_fuzzy("config.bin", Some("beta/env"), "alpha config", true).is_none());
    }

    #[test]
    fn test_item_score_spanning_without_slash() {
        // Query "uimod" cannot match "mod.rs" alone, so it falls back to "src/ui/mod.rs".
        let res = score_item_fuzzy("mod.rs", Some("src/ui"), "uimod", true).expect("spanning match");
        assert_eq!(res.description_matches, vec![4, 5]);
        assert_eq!(res.label_matches, vec![0, 1, 2]);
        assert!(res.score < LABEL_SCORE_THRESHOLD);
    }

    #[test]
    fn test_item_score_root_and_trailing_slash_edge_cases() {
        // Root-level file (no description) should not match a query containing a path separator.
        assert!(score_item_fuzzy("main.rs", None, "src/main", true).is_none());
        assert!(score_item_fuzzy("main.rs", Some(""), "src/main", true).is_none());

        // Filesystem root description "/" does not double-slash or produce out-of-bounds offsets.
        let root_file = score_item_fuzzy("hosts", Some("/"), "/hosts", true).expect("root file match");
        assert_eq!(root_file.description_matches, vec![0]);
        assert_eq!(root_file.label_matches, vec![0, 1, 2, 3, 4]);

        // Trailing slash targets files inside a folder, not a file with that name.
        assert!(score_item_fuzzy("a.rs", Some("src/dialogs"), "dialogs/", true).is_some());
        assert!(score_item_fuzzy("dialogs.rs", Some("src"), "dialogs/", true).is_none());
    }

    #[test]
    fn test_item_score_utf8_japanese_folder_and_file() {
        // "設定" (6 bytes) + "/" (1 byte) + "データ.bin"
        let res = score_item_fuzzy("データ.bin", Some("設定"), "設定/デ", true).expect("japanese path match");
        assert_eq!(res.description_matches, vec![0, 3]);
        assert_eq!(res.label_matches, vec![0]);
    }

    #[test]
    fn test_compare_scored_items_deterministic_tie_breaking() {
        let key = |score, has_label_match, label, description| ScoredItemKey {
            score,
            has_label_match,
            label,
            description,
        };

        // Prefer label match over description-only match on equal score.
        assert_eq!(
            compare_scored_items(&key(100, true, "mod.rs", "src"), &key(100, false, "a.rs", "src/mod")),
            std::cmp::Ordering::Less
        );
        // Prefer shorter description on equal score and label.
        assert_eq!(
            compare_scored_items(&key(100, true, "mod.rs", "src/a"), &key(100, true, "mod.rs", "src/a/b")),
            std::cmp::Ordering::Less
        );
        // Lexicographical tie-break for same-named files in equal-length sibling folders.
        assert_eq!(
            compare_scored_items(&key(100, true, "mod.rs", "dir_a"), &key(100, true, "mod.rs", "dir_b")),
            std::cmp::Ordering::Less
        );
    }
}
