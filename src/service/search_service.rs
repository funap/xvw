use crate::core::buffer::Buffer;
use crate::core::search::{self, SearchMode, SearchParseError, TextSearchFlags};
use gpui_kit::{App, Task};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// A service for executing asynchronous text and hex search queries across document buffers.
#[derive(Debug, Clone, Default)]
pub struct SearchService;

/// Query parameters for searching with a limit and optional cancellation.
pub struct LimitedSearchQuery {
    pub buffer: Buffer,
    pub query: String,
    pub mode: SearchMode,
    pub encoding: crate::core::encoding::Encoding,
    pub flags: TextSearchFlags,
    pub segments: Vec<Range<usize>>,
    pub max_results: usize,
    pub cancel: Option<Arc<AtomicBool>>,
}

pub const OVERVIEW_TAIL_BUCKETS: usize = 512;

/// Output of a bounded background search, including sampled tail overview ranges when truncated.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LimitedSearchOutput {
    pub ranges: Vec<Range<usize>>,
    pub truncated: bool,
    pub overview_tail_ranges: Vec<Range<usize>>,
}

/// Result of a bounded background search: `Ok(LimitedSearchOutput)` or `Err(SearchParseError)`.
pub type LimitedSearchResult = Result<LimitedSearchOutput, SearchParseError>;

/// Pure helper executing a bounded search and sampling representative tail ranges when truncated.
#[allow(clippy::too_many_arguments)]
pub fn execute_limited_search(
    data: &[u8],
    query: &str,
    mode: SearchMode,
    encoding: crate::core::encoding::Encoding,
    flags: TextSearchFlags,
    segments: &[Range<usize>],
    max_results: usize,
    cancel: Option<&AtomicBool>,
) -> LimitedSearchResult {
    let compiled = search::compile_search(query, mode, encoding, flags)?;
    let limit = if max_results == 0 || max_results == usize::MAX {
        search::SearchLimit::Unlimited
    } else {
        search::SearchLimit::Count(max_results.saturating_add(1))
    };
    let raw_ranges = search::find_ranges_segmented(data, &compiled, limit, segments, None, cancel);
    let truncated = max_results > 0 && max_results != usize::MAX && raw_ranges.len() > max_results;
    let ranges: Vec<Range<usize>> = if truncated {
        raw_ranges.into_iter().take(max_results).collect()
    } else {
        raw_ranges
    };
    let overview_tail_ranges = if truncated {
        let tail_start = ranges.last().map(|r| r.end).unwrap_or(0);
        search::sample_overview_ranges_segmented(data, &compiled, segments, tail_start, OVERVIEW_TAIL_BUCKETS, cancel)
    } else {
        Vec::new()
    };
    Ok(LimitedSearchOutput {
        ranges,
        truncated,
        overview_tail_ranges,
    })
}

impl SearchService {
    /// Creates a new `SearchService` instance.
    pub fn new() -> Self {
        Self
    }

    /// Searches for a query with truncation limit and cancellation (for SearchPanel & SearchBar match counting).
    /// Returns a Task yielding `Ok(LimitedSearchOutput)` or `Err(SearchParseError)`.
    pub fn search_with_limit(&self, params: LimitedSearchQuery, cx: &App) -> Task<LimitedSearchResult> {
        cx.background_executor().spawn(async move {
            execute_limited_search(
                params.buffer.data(),
                &params.query,
                params.mode,
                params.encoding,
                params.flags,
                &params.segments,
                params.max_results,
                params.cancel.as_deref(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::encoding::Encoding;

    #[test]
    fn test_search_service_new() {
        let service = SearchService::new();
        let _cloned = service.clone();
        assert_eq!(format!("{service:?}"), "SearchService");
    }

    fn limited_ranges(data: &[u8], query: &str, mode: SearchMode, flags: TextSearchFlags) -> Vec<Range<usize>> {
        execute_limited_search(data, query, mode, Encoding::Utf8, flags, &[], 100, None)
            .map(|output| output.ranges)
            .unwrap_or_default()
    }

    #[test]
    fn test_execute_limited_search_empty_query() {
        let results = limited_ranges(b"Hello, World!", "", SearchMode::Text, TextSearchFlags::default());
        assert!(results.is_empty());
    }

    #[test]
    fn test_execute_limited_search_text() {
        let results = limited_ranges(b"Hello, World! Hello!", "Hello", SearchMode::Text, TextSearchFlags::default());
        assert_eq!(results.iter().map(|r| r.start).collect::<Vec<_>>(), vec![0, 14]);
    }

    #[test]
    fn test_execute_limited_search_case_insensitive_and_regex() {
        let data = b"Hello, world! HELLO!";
        let ci = TextSearchFlags {
            case_insensitive: true,
            regex: false,
        };
        let starts = |ranges: Vec<Range<usize>>| ranges.into_iter().map(|r| r.start).collect::<Vec<_>>();
        assert_eq!(starts(limited_ranges(data, "hello", SearchMode::Text, ci)), vec![0, 14]);

        let re = TextSearchFlags {
            case_insensitive: true,
            regex: true,
        };
        assert_eq!(starts(limited_ranges(data, r"h[a-z]+o", SearchMode::Text, re)), vec![0, 14]);
    }

    #[test]
    fn test_execute_limited_search_hex() {
        let data = [0xAA, 0xBB, 0xCC, 0xAA, 0xBB];
        let results = limited_ranges(&data, "AA BB", SearchMode::Hex, TextSearchFlags::default());
        assert_eq!(results.iter().map(|r| r.start).collect::<Vec<_>>(), vec![0, 3]);
    }

    #[test]
    fn test_execute_limited_search_non_truncated_and_truncated_overview_tail() {
        let mut data = vec![0u8; 2000];
        for i in (0..100).step_by(2) {
            data[i] = 0xAA;
        }
        data[1500] = 0xAA;
        data[1900] = 0xAA;

        // Non-truncated search leaves overview_tail_ranges empty
        let full =
            execute_limited_search(&data, "AA", SearchMode::Hex, Encoding::Utf8, TextSearchFlags::default(), &[], 100, None).expect("valid limited search");
        assert!(!full.truncated);
        assert_eq!(full.ranges.len(), 52);
        assert!(full.overview_tail_ranges.is_empty());

        // Truncated search populates overview_tail_ranges spanning the tail
        let limited =
            execute_limited_search(&data, "AA", SearchMode::Hex, Encoding::Utf8, TextSearchFlags::default(), &[], 10, None).expect("valid truncated search");
        assert!(limited.truncated);
        assert_eq!(limited.ranges.len(), 10);
        assert!(!limited.overview_tail_ranges.is_empty());
        assert!(limited.overview_tail_ranges.iter().any(|r| r.start == 1500));
        assert!(limited.overview_tail_ranges.iter().any(|r| r.start == 1900));

        // 0 means unlimited (same semantics as usize::MAX)
        let unlimited =
            execute_limited_search(&data, "AA", SearchMode::Hex, Encoding::Utf8, TextSearchFlags::default(), &[], 0, None).expect("valid unlimited search");
        assert!(!unlimited.truncated);
        assert_eq!(unlimited.ranges.len(), 52);
        assert!(unlimited.overview_tail_ranges.is_empty());
    }

    #[test]
    fn test_execute_limited_search_usize_max_does_not_overflow() {
        let data = [0xAA, 0xBB, 0xAA];
        let output = execute_limited_search(&data, "AA", SearchMode::Hex, Encoding::Utf8, TextSearchFlags::default(), &[], usize::MAX, None)
            .expect("usize::MAX limit must succeed without overflow");
        assert!(!output.truncated);
        assert_eq!(output.ranges, vec![0..1, 2..3]);
        assert!(output.overview_tail_ranges.is_empty());
    }
}
