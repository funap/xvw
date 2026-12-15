use std::fmt::Write as _;
use std::io::Write;
use std::ops::Range;

use crate::core::address_map::AddressMap;
use crate::core::checksum::{crc32, sha256};
use crate::core::diff::DiffResult;
use crate::core::format::{HexCase, format_size_friendly, format_with_commas};
use crate::core::radix::{ByteGroupSize, digit_count, format_group_into};

use super::{
    ByteDiffState, DEFAULT_DIFF_HTML_MAX_INDEX_CHUNKS, DiffByteStats, DiffHtmlDisplayConfig, DiffHtmlExportConfig, DiffHtmlExportSummary, DiffHtmlLayout,
    DiffHtmlPalette, DiffHtmlPlanEstimate, DiffHtmlSideInput, collect_modified_chunks, compute_diff_byte_stats, estimate_diff_html_plan,
    resolve_effective_display,
};

#[inline]
fn is_bidi_or_control(c: char) -> bool {
    c.is_control()
        || c == '\u{FFFD}'
        || c == '\u{061C}'
        || c == '\u{200E}'
        || c == '\u{200F}'
        || ('\u{202A}'..='\u{202E}').contains(&c)
        || ('\u{2066}'..='\u{2069}').contains(&c)
}

fn write_escaped_str<W: Write>(w: &mut W, text: &str) -> std::io::Result<()> {
    for ch in text.chars() {
        write_escaped_char(w, ch)?;
    }
    Ok(())
}

fn write_escaped_char<W: Write>(w: &mut W, ch: char) -> std::io::Result<()> {
    let safe = if is_bidi_or_control(ch) { '.' } else { ch };
    match safe {
        '&' => w.write_all(b"&amp;"),
        '<' => w.write_all(b"&lt;"),
        '>' => w.write_all(b"&gt;"),
        '"' => w.write_all(b"&quot;"),
        '\'' => w.write_all(b"&#39;"),
        _ => {
            let mut buf = [0u8; 4];
            let encoded = safe.encode_utf8(&mut buf);
            w.write_all(encoded.as_bytes())
        }
    }
}

fn write_sanitized_css_val<W: Write>(w: &mut W, value: &str) -> std::io::Result<()> {
    for ch in value.chars() {
        if !ch.is_control() && !matches!(ch, '{' | '}' | ';' | '<' | '>') {
            let mut buf = [0u8; 4];
            let encoded = ch.encode_utf8(&mut buf);
            w.write_all(encoded.as_bytes())?;
        }
    }
    Ok(())
}

fn write_palette_css_root<W: Write>(w: &mut W, palette: &DiffHtmlPalette) -> std::io::Result<()> {
    let color_scheme = if palette.is_dark { "dark" } else { "light" };
    writeln!(w, ":root {{")?;
    writeln!(w, "  color-scheme: {color_scheme};")?;
    let vars = [
        ("--bg", palette.bg.as_str()),
        ("--surface", palette.surface.as_str()),
        ("--surface-2", palette.surface_2.as_str()),
        ("--border", palette.border.as_str()),
        ("--fg", palette.fg.as_str()),
        ("--muted", palette.muted.as_str()),
        ("--accent", palette.accent.as_str()),
        ("--btn-bg", palette.btn_bg.as_str()),
        ("--btn-fg", palette.btn_fg.as_str()),
        ("--btn-hover-bg", palette.btn_hover_bg.as_str()),
        ("--btn-hover-fg", palette.btn_hover_fg.as_str()),
        ("--btn-active-bg", palette.btn_active_bg.as_str()),
        ("--btn-active-fg", palette.btn_active_fg.as_str()),
        ("--btn-active-hover-bg", palette.btn_active_hover_bg.as_str()),
        ("--btn-active-hover-fg", palette.btn_active_hover_fg.as_str()),
        ("--ok-bg", palette.ok_bg.as_str()),
        ("--ok-fg", palette.ok_fg.as_str()),
        ("--mod-bg", palette.mod_bg.as_str()),
        ("--mod-fg", palette.mod_fg.as_str()),
        ("--mod-bd", palette.mod_bd.as_str()),
        ("--rem-bg", palette.rem_bg.as_str()),
        ("--rem-fg", palette.rem_fg.as_str()),
        ("--rem-bd", palette.rem_bd.as_str()),
        ("--add-bg", palette.add_bg.as_str()),
        ("--add-fg", palette.add_fg.as_str()),
        ("--add-bd", palette.add_bd.as_str()),
        ("--warn-bg", palette.warn_bg.as_str()),
        ("--warn-fg", palette.warn_fg.as_str()),
        ("--warn-bd", palette.warn_bd.as_str()),
        ("--row-diff-bg", palette.row_diff_bg.as_str()),
        ("--hover-bg", palette.hover_bg.as_str()),
        ("--active-chunk-bd", palette.active_chunk_bd.as_str()),
    ];
    for (name, val) in vars {
        write!(w, "  {name}: ")?;
        write_sanitized_css_val(w, val)?;
        writeln!(w, ";")?;
    }
    writeln!(w, "}}")
}

fn format_hex_digest(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn format_similarity(stats: &DiffByteStats) -> String {
    if stats.total_diff_bytes == 0 {
        return "100.00%".to_string();
    }
    let capped = stats.similarity_percent.min(99.99);
    format!("{capped:.2}%")
}

fn format_size_delta_label(this_len: usize, other_len: usize) -> Option<(String, bool)> {
    if this_len == other_len {
        return None;
    }
    let diff = this_len.abs_diff(other_len);
    let is_larger = this_len > other_len;
    let sign = if is_larger { '+' } else { '-' };
    let amount = if diff < 1024 { format!("{diff} B") } else { format_size_friendly(diff) };
    Some((format!("{sign}{amount}"), is_larger))
}

fn is_non_trivial_address_map(map: &AddressMap, data_len: usize) -> bool {
    if map.base_address() != 0 || map.has_gaps() || map.segments.len() > 1 {
        return true;
    }
    map.segments
        .first()
        .is_some_and(|seg| seg.buffer_offset != 0 || (seg.length < data_len && seg.length != usize::MAX))
}

fn compute_address_width(left: &DiffHtmlSideInput<'_>, right: &DiffHtmlSideInput<'_>, max_len: usize) -> usize {
    let mut max_addr = max_len.saturating_sub(1);
    if !left.data.is_empty() {
        max_addr = max_addr.max(left.address_map.offset_to_address(left.data.len() - 1));
    }
    if !right.data.is_empty() {
        max_addr = max_addr.max(right.address_map.offset_to_address(right.data.len() - 1));
    }
    if max_addr > 0xFFFF_FFFF_FFFF {
        16
    } else if max_addr > 0xFFFF_FFFF {
        12
    } else {
        8
    }
}

fn state_for_offset(offset: usize, left_len: usize, right_len: usize, row_chunks: &[(usize, usize)]) -> Option<ByteDiffState> {
    let in_left = offset < left_len;
    let in_right = offset < right_len;
    if !in_left && !in_right {
        return None;
    }
    if in_left && !in_right {
        return Some(ByteDiffState::Removed);
    }
    if !in_left && in_right {
        return Some(ByteDiffState::Added);
    }

    let is_modified = row_chunks.iter().any(|&(start, len)| offset >= start && offset < start.saturating_add(len));
    Some(if is_modified { ByteDiffState::Modified } else { ByteDiffState::Equal })
}

fn state_for_side_span(
    start_offset: usize,
    end_offset: usize,
    is_left: bool,
    left_len: usize,
    right_len: usize,
    row_chunks: &[(usize, usize)],
) -> Option<ByteDiffState> {
    let mut combined: Option<ByteDiffState> = None;
    for offset in start_offset..end_offset {
        let st = match state_for_offset(offset, left_len, right_len, row_chunks) {
            Some(s) => s,
            None => continue,
        };
        let side_relevant = if is_left { offset < left_len } else { offset < right_len };
        if !side_relevant {
            continue;
        }
        combined = Some(match (combined, st) {
            (_, ByteDiffState::Modified) | (Some(ByteDiffState::Modified), _) => ByteDiffState::Modified,
            (_, ByteDiffState::Removed) | (Some(ByteDiffState::Removed), _) => ByteDiffState::Removed,
            (_, ByteDiffState::Added) | (Some(ByteDiffState::Added), _) => ByteDiffState::Added,
            (_, ByteDiffState::Equal) => ByteDiffState::Equal,
        });
    }
    combined
}

fn state_css_class(state: Option<ByteDiffState>) -> &'static str {
    match state {
        Some(ByteDiffState::Equal) => "st-eq",
        Some(ByteDiffState::Modified) => "st-mod",
        Some(ByteDiffState::Removed) => "st-rem",
        Some(ByteDiffState::Added) => "st-add",
        None => "st-empty",
    }
}

fn classify_chunk_kind(offset: usize, length: usize, left_len: usize, right_len: usize) -> (&'static str, &'static str) {
    let min_len = left_len.min(right_len);
    let end = offset.saturating_add(length);
    if offset < min_len {
        if end <= min_len {
            ("Modified", "badge-mod")
        } else if left_len > right_len {
            ("Modified + Removed", "badge-mod")
        } else {
            ("Modified + Added", "badge-mod")
        }
    } else if left_len > right_len {
        ("Removed", "badge-rem")
    } else {
        ("Added", "badge-add")
    }
}

fn format_preview_bytes(data: &[u8], offset: usize, max_bytes: usize, hex_case: HexCase) -> String {
    if offset >= data.len() || max_bytes == 0 {
        return "—".to_string();
    }
    let end = offset.saturating_add(max_bytes).min(data.len());
    let mut out = String::new();
    for (i, &b) in data[offset..end].iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&hex_case.format_byte(b));
    }
    out
}

fn write_folded_gap_row<W: Write>(w: &mut W, row_range: Range<usize>, bpr: usize, max_len: usize, addr_width: usize, hex_case: HexCase) -> std::io::Result<()> {
    if row_range.is_empty() {
        return Ok(());
    }
    let start_byte = row_range.start.saturating_mul(bpr).min(max_len);
    let end_byte = row_range.end.saturating_mul(bpr).min(max_len);
    if end_byte <= start_byte {
        return Ok(());
    }
    let omitted_bytes = end_byte - start_byte;
    let omitted_rows = row_range.len();
    let start_hex = hex_case.format_prefixed_pad(start_byte, addr_width);
    let end_hex = hex_case.format_prefixed_pad(end_byte.saturating_sub(1), addr_width);
    let bytes_str = format_with_commas(omitted_bytes);
    let rows_str = format_with_commas(omitted_rows);
    let row_word = if omitted_rows == 1 { "row" } else { "rows" };

    writeln!(
        w,
        "<div class=\"gap-row\">&#x22ef; {bytes_str} identical bytes omitted ({start_hex} &ndash; {end_hex}, {rows_str} {row_word}) &#x22ef;</div>"
    )
}

#[allow(clippy::too_many_arguments)]
fn write_side_content<W: Write>(
    w: &mut W,
    is_left: bool,
    row_start: usize,
    bpr: usize,
    side: &DiffHtmlSideInput<'_>,
    other_len: usize,
    row_chunks: &[(usize, usize)],
    display: &DiffHtmlDisplayConfig,
    addr_width: usize,
    include_text: bool,
    emit_inspector_attrs: bool,
) -> std::io::Result<()> {
    let left_len = if is_left { side.data.len() } else { other_len };
    let right_len = if is_left { other_len } else { side.data.len() };
    let side_class = if is_left { "side-left" } else { "side-right" };
    let side_tag = if is_left { "-" } else { "+" };

    write!(w, "<div class=\"side {side_class}\">")?;
    write!(w, "<span class=\"side-tag\">{side_tag}</span>")?;

    // Side address / offset (shown in Unified mode and whenever custom AddressMap is active)
    if row_start < side.data.len() {
        let addr = side.address_map.offset_to_address(row_start);
        let addr_str = display.hex_case.format_offset(addr, addr_width);
        write!(w, "<span class=\"side-addr\">{addr_str}</span>")?;
    } else {
        let dashes = "-".repeat(addr_width);
        write!(w, "<span class=\"side-addr is-eof\">{dashes}</span>")?;
    }

    // Bytes column
    write!(w, "<span class=\"bytes\">")?;
    let group_bytes = display.group_size.byte_count();
    let expected_digits = digit_count(display.radix, display.group_size);
    let mut cell_buf = String::with_capacity(expected_digits);
    let mut col = 0usize;

    while col < bpr {
        if col > 0 {
            if bpr >= 16 && col.is_multiple_of(8) {
                w.write_all(b"<span class=\"gap\">  </span>")?;
            } else {
                w.write_all(b" ")?;
            }
        }

        let slot_len = group_bytes.min(bpr - col);
        let byte_start = row_start.saturating_add(col);
        let byte_end = byte_start.saturating_add(slot_len);

        let avail_end = byte_end.min(side.data.len());
        if byte_start < avail_end {
            let slice = &side.data[byte_start..avail_end];
            let state = state_for_side_span(byte_start, byte_end, is_left, left_len, right_len, row_chunks);
            let cls = state_css_class(state);

            cell_buf.clear();
            format_group_into(
                &mut cell_buf,
                slice,
                0,
                display.radix,
                display.group_size,
                display.is_big_endian,
                display.hex_case,
            );

            write!(w, "<span class=\"cell {cls}\"")?;
            if emit_inspector_attrs {
                if display.group_size == ByteGroupSize::One {
                    write!(w, " data-i=\"{col}\" data-v=\"{}\"", slice[0])?;
                } else {
                    let end_col = col + slice.len() - 1;
                    write!(w, " data-i=\"{col}\"")?;
                    if end_col > col {
                        write!(w, " data-ie=\"{end_col}\"")?;
                    }
                    write!(w, " data-h=\"")?;
                    for (idx, &b) in slice.iter().enumerate() {
                        if idx > 0 {
                            w.write_all(b" ")?;
                        }
                        write!(w, "{}", display.hex_case.format_byte(b))?;
                    }
                    w.write_all(b"\"")?;
                }
            }
            w.write_all(b">")?;
            write_escaped_str(w, &cell_buf)?;
            w.write_all(b"</span>")?;
        } else {
            let empty_pad = " ".repeat(expected_digits);
            write!(w, "<span class=\"cell st-empty\">{empty_pad}</span>")?;
        }

        col += slot_len;
    }
    w.write_all(b"</span>")?;

    // Text column
    if include_text {
        w.write_all(b"<span class=\"text\">")?;
        let mut tcol = 0usize;
        while tcol < bpr {
            let off = row_start.saturating_add(tcol);
            if off >= side.data.len() {
                break;
            }
            let (ch, char_len) = match display.encoding.decode_char_at(side.data, off) {
                Some((c, len)) => (c, len.max(1)),
                None => ('.', 1),
            };
            let span_end = off.saturating_add(char_len).min(side.data.len());
            let state = state_for_side_span(off, span_end, is_left, left_len, right_len, row_chunks);
            let cls = state_css_class(state);
            let end_col = (tcol + char_len).min(bpr).saturating_sub(1);

            write!(w, "<span class=\"tcell {cls}\"")?;
            if emit_inspector_attrs {
                write!(w, " data-ti=\"{tcol}\"")?;
                if end_col > tcol {
                    write!(w, " data-te=\"{end_col}\"")?;
                }
            }
            w.write_all(b">")?;
            write_escaped_char(w, ch)?;
            w.write_all(b"</span>")?;

            tcol = tcol.saturating_add(char_len);
        }
        w.write_all(b"</span>")?;
    }

    w.write_all(b"</div>")
}

struct HtmlReportRenderer<'a> {
    left: &'a DiffHtmlSideInput<'a>,
    right: &'a DiffHtmlSideInput<'a>,
    config: &'a DiffHtmlExportConfig,
    settings: super::DiffHtmlExportSettings,
    display: DiffHtmlDisplayConfig,
    bpr: usize,
    max_len: usize,
    stats: DiffByteStats,
    plan: DiffHtmlPlanEstimate,
    modified_chunks: Vec<(usize, usize)>,
    addr_width: usize,
    has_custom_addr: bool,
    emit_inspector_attrs: bool,
}

impl<'a> HtmlReportRenderer<'a> {
    fn new(left: &'a DiffHtmlSideInput<'a>, right: &'a DiffHtmlSideInput<'a>, diff: &DiffResult, config: &'a DiffHtmlExportConfig) -> Self {
        let settings = config.settings.clone().sanitized();
        let display = resolve_effective_display(config.display, &settings);
        let bpr = display.bytes_per_row.max(1);
        let max_len = left.data.len().max(right.data.len());
        let stats = compute_diff_byte_stats(left.data.len(), right.data.len(), diff);
        let plan = estimate_diff_html_plan(left.data.len(), right.data.len(), diff, &settings, bpr);
        let modified_chunks = collect_modified_chunks(diff, max_len);
        let addr_width = compute_address_width(left, right, max_len);
        let has_custom_addr = is_non_trivial_address_map(left.address_map, left.data.len()) || is_non_trivial_address_map(right.address_map, right.data.len());
        let emit_inspector_attrs = settings.interactive && settings.interactive_inspector;

        Self {
            left,
            right,
            config,
            settings,
            display,
            bpr,
            max_len,
            stats,
            plan,
            modified_chunks,
            addr_width,
            has_custom_addr,
            emit_inspector_attrs,
        }
    }

    fn side_checksums(&self, side: &DiffHtmlSideInput<'_>) -> (Option<[u8; 32]>, Option<u32>) {
        if self.settings.include_checksums {
            (
                Some(side.sha256.unwrap_or_else(|| sha256(side.data))),
                Some(side.crc32.unwrap_or_else(|| crc32(side.data))),
            )
        } else {
            (None, None)
        }
    }

    fn write_head<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        let mode_attr = if self.config.palette.is_dark { "dark" } else { "light" };
        writeln!(writer, "<!DOCTYPE html>")?;
        writeln!(writer, "<html lang=\"en\" data-theme-mode=\"{mode_attr}\">")?;
        writeln!(writer, "<head>")?;
        writeln!(writer, "<meta charset=\"utf-8\">")?;
        writeln!(writer, "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">")?;
        write!(writer, "<title>Diff Report: ")?;
        write_escaped_str(writer, self.left.display_name)?;
        write!(writer, " &harr; ")?;
        write_escaped_str(writer, self.right.display_name)?;
        writeln!(writer, "</title>")?;
        writeln!(writer, "<style>")?;
        write_palette_css_root(writer, &self.config.palette)?;
        writeln!(writer, "{REPORT_CSS}</style>")?;
        writeln!(writer, "</head>")
    }

    fn write_header<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        let (left_sha, left_crc) = self.side_checksums(self.left);
        let (right_sha, right_crc) = self.side_checksums(self.right);

        writeln!(writer, "<header class=\"report-header\">")?;
        writeln!(writer, "<div class=\"header-top\">")?;
        write!(writer, "<h1>")?;
        write_escaped_str(writer, self.left.display_name)?;
        write!(writer, " <span class=\"arrow\">&harr;</span> ")?;
        write_escaped_str(writer, self.right.display_name)?;
        writeln!(writer, "</h1>")?;
        write!(writer, "<div class=\"generated-at\">Generated: ")?;
        write_escaped_str(writer, &self.config.generated_at_utc)?;
        writeln!(writer, "</div>")?;
        writeln!(writer, "</div>")?;

        writeln!(writer, "<div class=\"summary-grid\">")?;
        write_side_summary_card(
            writer,
            "Left (-)",
            "card-left",
            self.left,
            self.right.data.len(),
            left_sha.as_ref(),
            left_crc,
            self.settings.include_full_paths,
            self.display.hex_case,
        )?;
        write_side_summary_card(
            writer,
            "Right (+)",
            "card-right",
            self.right,
            self.left.data.len(),
            right_sha.as_ref(),
            right_crc,
            self.settings.include_full_paths,
            self.display.hex_case,
        )?;
        write_diff_summary_card(writer, &self.stats, &self.plan)?;
        writeln!(writer, "</div>")?;
        writeln!(writer, "</header>")
    }

    fn write_chunk_index<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        if self.modified_chunks.is_empty() {
            return Ok(());
        }

        let open_attr = if self.modified_chunks.len() <= 25 { " open" } else { "" };
        writeln!(writer, "<details class=\"chunk-index\"{open_attr}>")?;
        writeln!(
            writer,
            "<summary>Difference Index ({} {})</summary>",
            format_with_commas(self.modified_chunks.len()),
            if self.modified_chunks.len() == 1 { "chunk" } else { "chunks" }
        )?;
        writeln!(writer, "<div class=\"chunk-index-wrap\">")?;
        writeln!(
            writer,
            "<table class=\"index-table\"><thead><tr><th>#</th><th>Offset Range</th><th>Length</th><th>Kind</th><th>Preview (Left &rarr; Right)</th></tr></thead><tbody>"
        )?;

        let shown_chunks = self.modified_chunks.len().min(DEFAULT_DIFF_HTML_MAX_INDEX_CHUNKS);
        for (idx, &(offset, length)) in self.modified_chunks.iter().take(shown_chunks).enumerate() {
            let end_incl = offset.saturating_add(length - 1);
            let start_str = self.display.hex_case.format_prefixed_pad(offset, self.addr_width);
            let end_str = self.display.hex_case.format_prefixed_pad(end_incl, self.addr_width);
            let (kind_label, kind_cls) = classify_chunk_kind(offset, length, self.left.data.len(), self.right.data.len());
            let left_prev = format_preview_bytes(self.left.data, offset, length.min(8), self.display.hex_case);
            let right_prev = format_preview_bytes(self.right.data, offset, length.min(8), self.display.hex_case);
            let ellipsis = if length > 8 { " &hellip;" } else { "" };

            write!(writer, "<tr>")?;
            if idx < self.plan.exported_diff_chunks {
                write!(writer, "<td><a href=\"#chunk-{idx}\">#{}</a></td>", idx + 1)?;
            } else {
                write!(writer, "<td>#{} <span class=\"muted\">(omitted)</span></td>", idx + 1)?;
            }
            write!(writer, "<td class=\"mono\">{start_str} .. {end_str}</td>")?;
            write!(writer, "<td class=\"mono\">{} B</td>", format_with_commas(length))?;
            write!(writer, "<td><span class=\"kind-badge {kind_cls}\">{kind_label}</span></td>")?;
            write!(writer, "<td class=\"mono\">{left_prev}{ellipsis} &rarr; {right_prev}{ellipsis}</td>")?;
            writeln!(writer, "</tr>")?;
        }

        writeln!(writer, "</tbody></table>")?;
        if self.modified_chunks.len() > DEFAULT_DIFF_HTML_MAX_INDEX_CHUNKS {
            writeln!(
                writer,
                "<div class=\"index-note\">Showing first {} of {} differing chunks.</div>",
                DEFAULT_DIFF_HTML_MAX_INDEX_CHUNKS,
                format_with_commas(self.modified_chunks.len())
            )?;
        }
        writeln!(writer, "</div></details>")
    }

    fn write_toolbar<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        if !(self.settings.interactive && (self.settings.interactive_view_toggles || self.settings.interactive_navigation)) {
            return Ok(());
        }

        writeln!(writer, "<div class=\"toolbar\" id=\"xvw-toolbar\">")?;
        if self.settings.interactive_view_toggles {
            let sbs_active = if self.settings.layout == DiffHtmlLayout::SideBySide {
                " is-active"
            } else {
                ""
            };
            let uni_active = if self.settings.layout == DiffHtmlLayout::Unified { " is-active" } else { "" };
            writeln!(writer, "<div class=\"tb-group\" role=\"group\" aria-label=\"Layout\">")?;
            writeln!(
                writer,
                "<button type=\"button\" class=\"tb-btn{sbs_active}\" data-set-layout=\"side-by-side\">Side-by-Side</button>"
            )?;
            writeln!(
                writer,
                "<button type=\"button\" class=\"tb-btn{uni_active}\" data-set-layout=\"unified\">Unified</button>"
            )?;
            writeln!(writer, "</div>")?;
        }

        if self.settings.interactive_navigation {
            let nav_disabled = if self.plan.exported_diff_chunks == 0 { " disabled" } else { "" };
            writeln!(writer, "<div class=\"tb-group tb-nav\">")?;
            writeln!(
                writer,
                "<button type=\"button\" class=\"tb-btn\" id=\"btn-diff-only\" aria-pressed=\"false\">Diff rows only</button>"
            )?;
            writeln!(
                writer,
                "<button type=\"button\" class=\"tb-btn\" id=\"btn-prev-diff\"{nav_disabled}>Prev</button>"
            )?;
            writeln!(
                writer,
                "<span class=\"nav-status\" id=\"diff-nav-status\" data-total=\"{}\">Diff 0/{}</span>",
                self.plan.exported_diff_chunks, self.plan.exported_diff_chunks
            )?;
            writeln!(
                writer,
                "<button type=\"button\" class=\"tb-btn\" id=\"btn-next-diff\"{nav_disabled}>Next</button>"
            )?;
            writeln!(writer, "<span class=\"kbd-hint\">n / p</span>")?;
            writeln!(writer, "</div>")?;
        }
        writeln!(writer, "</div>")
    }

    fn write_diff_table_header<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        writeln!(writer, "<div class=\"diff-header-row\">")?;
        writeln!(writer, "<div class=\"row-gutter\">Offset</div>")?;
        write!(writer, "<div class=\"side-hdr side-left\" title=\"Left (-): ")?;
        write_escaped_str(writer, self.left.display_name)?;
        write!(writer, "\">Left (-): ")?;
        write_escaped_str(writer, self.left.display_name)?;
        writeln!(writer, "</div>")?;
        write!(writer, "<div class=\"side-hdr side-right\" title=\"Right (+): ")?;
        write_escaped_str(writer, self.right.display_name)?;
        write!(writer, "\">Right (+): ")?;
        write_escaped_str(writer, self.right.display_name)?;
        writeln!(writer, "</div>")?;
        write!(writer, "<div class=\"side-hdr side-hdr-unified\" title=\"Left (-): ")?;
        write_escaped_str(writer, self.left.display_name)?;
        write!(writer, " / Right (+): ")?;
        write_escaped_str(writer, self.right.display_name)?;
        write!(writer, "\">Left (-): ")?;
        write_escaped_str(writer, self.left.display_name)?;
        write!(writer, " <span class=\"arrow\">/</span> Right (+): ")?;
        write_escaped_str(writer, self.right.display_name)?;
        writeln!(writer, "</div>")?;
        writeln!(writer, "</div>")
    }

    fn write_diff_table_rows<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        if self.stats.max_len == 0 {
            return writeln!(writer, "<div class=\"gap-row\">Both files are empty (0 bytes).</div>");
        }
        if self.plan.row_ranges.is_empty() {
            return write_folded_gap_row(
                writer,
                0..self.plan.total_file_rows,
                self.bpr,
                self.max_len,
                self.addr_width,
                self.display.hex_case,
            );
        }

        let mut prev_end_row = 0usize;
        let mut next_chunk_to_anchor = 0usize;

        for range in &self.plan.row_ranges {
            if range.start > prev_end_row {
                write_folded_gap_row(
                    writer,
                    prev_end_row..range.start,
                    self.bpr,
                    self.max_len,
                    self.addr_width,
                    self.display.hex_case,
                )?;
            }

            for row_idx in range.clone() {
                let row_start = row_idx.saturating_mul(self.bpr);
                let row_end = row_start.saturating_add(self.bpr).min(self.max_len);

                let overlap_start = self.modified_chunks.partition_point(|&(off, len)| off.saturating_add(len) <= row_start);
                let overlap_end = self.modified_chunks[overlap_start..].partition_point(|&(off, _)| off < row_end) + overlap_start;
                let row_chunks = &self.modified_chunks[overlap_start..overlap_end];

                while next_chunk_to_anchor < self.modified_chunks.len() && self.modified_chunks[next_chunk_to_anchor].0 / self.bpr < row_idx {
                    next_chunk_to_anchor += 1;
                }
                let anchor_start = next_chunk_to_anchor;
                while next_chunk_to_anchor < self.modified_chunks.len() && self.modified_chunks[next_chunk_to_anchor].0 / self.bpr == row_idx {
                    next_chunk_to_anchor += 1;
                }

                let row_kind_cls = if row_chunks.is_empty() { "is-equal" } else { "is-diff" };
                let row_offset_str = self.display.hex_case.format_offset(row_start, self.addr_width);

                write!(writer, "<div class=\"diff-row {row_kind_cls}\"")?;
                if self.emit_inspector_attrs {
                    write!(writer, " data-off=\"{row_start}\"")?;
                }
                if anchor_start < next_chunk_to_anchor {
                    write!(writer, " data-has-chunk=\"1\"")?;
                }
                writer.write_all(b">")?;

                write!(writer, "<div class=\"row-gutter\">")?;
                for chunk_idx in anchor_start..next_chunk_to_anchor {
                    write!(writer, "<a id=\"chunk-{chunk_idx}\" class=\"chunk-anchor\" data-chunk-idx=\"{chunk_idx}\"></a>")?;
                }
                write!(writer, "{row_offset_str}</div>")?;

                write_side_content(
                    writer,
                    true,
                    row_start,
                    self.bpr,
                    self.left,
                    self.right.data.len(),
                    row_chunks,
                    &self.display,
                    self.addr_width,
                    self.settings.include_text_column,
                    self.emit_inspector_attrs,
                )?;
                write_side_content(
                    writer,
                    false,
                    row_start,
                    self.bpr,
                    self.right,
                    self.left.data.len(),
                    row_chunks,
                    &self.display,
                    self.addr_width,
                    self.settings.include_text_column,
                    self.emit_inspector_attrs,
                )?;

                writeln!(writer, "</div>")?;
            }

            prev_end_row = range.end;
        }

        if !self.plan.truncated && prev_end_row < self.plan.total_file_rows {
            write_folded_gap_row(
                writer,
                prev_end_row..self.plan.total_file_rows,
                self.bpr,
                self.max_len,
                self.addr_width,
                self.display.hex_case,
            )?;
        }
        Ok(())
    }

    fn write_diff_table<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        let layout_attr = self.settings.layout.cli_value();
        let custom_addr_attr = if self.has_custom_addr { "true" } else { "false" };
        let text_col_attr = if self.settings.include_text_column { "true" } else { "false" };
        writeln!(
            writer,
            "<main id=\"diff-main\" class=\"diff-main\" data-layout=\"{layout_attr}\" data-diff-only=\"false\" data-custom-addr=\"{custom_addr_attr}\" data-text-col=\"{text_col_attr}\" style=\"--gutter-w: calc({}ch + 22px);\">",
            self.addr_width
        )?;
        writeln!(writer, "<div class=\"diff-table\" id=\"diff-table\">")?;
        self.write_diff_table_header(writer)?;
        self.write_diff_table_rows(writer)?;
        writeln!(writer, "</div>")?;
        writeln!(writer, "</main>")
    }

    fn write_interactive_footer<W: Write>(&self, writer: &mut W) -> std::io::Result<()> {
        if self.emit_inspector_attrs {
            writeln!(
                writer,
                "<div id=\"xvw-inspector\" class=\"inspector-bar\" aria-live=\"polite\">Hover or click any byte cell to inspect offset, Left/Right values, and delta.</div>"
            )?;
        }

        if self.settings.has_any_interactive_script() {
            writeln!(writer, "<script>")?;
            writeln!(writer, "(function(){{")?;
            if self.settings.interactive_view_toggles {
                writeln!(writer, "{JS_VIEW_TOGGLES}")?;
            }
            if self.settings.interactive_navigation {
                writeln!(writer, "{JS_NAVIGATION}")?;
            }
            if self.settings.interactive_inspector {
                writeln!(writer, "{JS_INSPECTOR}")?;
            }
            writeln!(writer, "}})();")?;
            writeln!(writer, "</script>")?;
        }
        Ok(())
    }

    fn summary(&self) -> DiffHtmlExportSummary {
        DiffHtmlExportSummary {
            stats: self.stats,
            exported_rows: self.plan.exported_rows,
            planned_rows: self.plan.planned_rows,
            truncated: self.plan.truncated,
            omitted_diff_chunks: self.plan.omitted_diff_chunks,
        }
    }
}

/// Streams a complete self-contained HTML5 diff report to `writer`.
pub fn write_diff_html<W: Write>(
    writer: &mut W,
    left: &DiffHtmlSideInput<'_>,
    right: &DiffHtmlSideInput<'_>,
    diff: &DiffResult,
    config: &DiffHtmlExportConfig,
) -> std::io::Result<DiffHtmlExportSummary> {
    let renderer = HtmlReportRenderer::new(left, right, diff, config);

    renderer.write_head(writer)?;
    writeln!(writer, "<body>")?;
    writeln!(writer, "<div class=\"page\">")?;
    renderer.write_header(writer)?;
    if renderer.plan.truncated {
        write_truncation_banner(writer, &renderer.plan, renderer.addr_width, renderer.display.hex_case)?;
    }
    renderer.write_chunk_index(writer)?;
    renderer.write_toolbar(writer)?;
    renderer.write_diff_table(writer)?;
    if renderer.plan.truncated {
        write_truncation_banner(writer, &renderer.plan, renderer.addr_width, renderer.display.hex_case)?;
    }
    writeln!(writer, "</div>")?;
    renderer.write_interactive_footer(writer)?;
    writeln!(writer, "</body>")?;
    writeln!(writer, "</html>")?;

    Ok(renderer.summary())
}

/// Convenience helper that renders a diff HTML report directly into a `String`.
#[allow(dead_code)]
pub fn render_diff_html_to_string(left: &DiffHtmlSideInput<'_>, right: &DiffHtmlSideInput<'_>, diff: &DiffResult, config: &DiffHtmlExportConfig) -> String {
    let mut out = Vec::with_capacity(8192);
    write_diff_html(&mut out, left, right, diff, config).expect("writing HTML into Vec<u8> must not fail");
    String::from_utf8(out).expect("generated HTML must be valid UTF-8")
}

#[allow(clippy::too_many_arguments)]
fn write_side_summary_card<W: Write>(
    w: &mut W,
    role_label: &str,
    card_class: &str,
    side: &DiffHtmlSideInput<'_>,
    other_len: usize,
    sha: Option<&[u8; 32]>,
    crc: Option<u32>,
    include_full_paths: bool,
    hex_case: HexCase,
) -> std::io::Result<()> {
    writeln!(w, "<section class=\"summary-card {card_class}\">")?;
    writeln!(w, "<div class=\"card-label\">{role_label}</div>")?;
    write!(w, "<div class=\"card-title\">")?;
    write_escaped_str(w, side.display_name)?;
    if side.is_dirty {
        write!(w, " <span class=\"status-badge badge-warn\">Unsaved</span>")?;
    }
    if side.is_read_only {
        write!(w, " <span class=\"status-badge badge-muted\">Read-only</span>")?;
    }
    writeln!(w, "</div>")?;

    if include_full_paths && let Some(path) = side.full_path {
        write!(w, "<div class=\"card-path mono\">")?;
        write_escaped_str(w, path)?;
        writeln!(w, "</div>")?;
    }

    write!(w, "<div class=\"card-stat\">Size: <span class=\"mono\">")?;
    write_escaped_str(w, &format_size_friendly(side.data.len()))?;
    write!(w, "</span>")?;
    if let Some((delta_str, is_larger)) = format_size_delta_label(side.data.len(), other_len) {
        let delta_cls = if is_larger { "badge-add" } else { "badge-rem" };
        write!(w, " <span class=\"kind-badge {delta_cls}\">{delta_str}</span>")?;
    }
    writeln!(w, "</div>")?;

    if let Some(sha_bytes) = sha {
        let sha_hex = format_hex_digest(sha_bytes);
        writeln!(w, "<div class=\"card-hash mono\">SHA-256: <span>{sha_hex}</span></div>")?;
    }
    if let Some(crc_val) = crc {
        let crc_hex = hex_case.format_u32(crc_val);
        writeln!(w, "<div class=\"card-hash mono\">CRC32: <span>0x{crc_hex}</span></div>")?;
    }

    writeln!(w, "</section>")
}

fn write_diff_summary_card<W: Write>(w: &mut W, stats: &DiffByteStats, plan: &DiffHtmlPlanEstimate) -> std::io::Result<()> {
    writeln!(w, "<section class=\"summary-card card-diff\">")?;
    writeln!(w, "<div class=\"card-label\">Comparison Summary</div>")?;

    if stats.total_diff_bytes == 0 {
        writeln!(w, "<div class=\"card-title\"><span class=\"status-badge badge-ok\">Identical</span></div>")?;
        writeln!(w, "<div class=\"card-stat\">0 differing bytes across 0 chunks (100.00% identical)</div>")?;
    } else {
        let sim = format_similarity(stats);
        let diff_str = format_with_commas(stats.total_diff_bytes);
        let chunk_str = format_with_commas(stats.diff_chunk_count);
        let chunk_word = if stats.diff_chunk_count == 1 { "chunk" } else { "chunks" };
        writeln!(
            w,
            "<div class=\"card-title\"><span class=\"status-badge badge-diff\">{diff_str} B differ</span> <span class=\"sim\">{sim} identical</span></div>"
        )?;
        writeln!(w, "<div class=\"card-stat\">{chunk_str} {chunk_word}</div>")?;
        writeln!(w, "<div class=\"breakdown-row\">")?;
        writeln!(
            w,
            "<span class=\"kind-badge badge-mod\">Modified: {} B</span>",
            format_with_commas(stats.modified_bytes)
        )?;
        writeln!(
            w,
            "<span class=\"kind-badge badge-rem\">Removed: {} B</span>",
            format_with_commas(stats.removed_bytes)
        )?;
        writeln!(
            w,
            "<span class=\"kind-badge badge-add\">Added: {} B</span>",
            format_with_commas(stats.added_bytes)
        )?;
        writeln!(w, "</div>")?;
    }

    writeln!(
        w,
        "<div class=\"card-stat muted\">Exported rows: {} / {} total file rows</div>",
        format_with_commas(plan.exported_rows),
        format_with_commas(plan.total_file_rows)
    )?;
    writeln!(w, "</section>")
}

fn write_truncation_banner<W: Write>(w: &mut W, plan: &DiffHtmlPlanEstimate, addr_width: usize, hex_case: HexCase) -> std::io::Result<()> {
    let at_offset = plan
        .truncated_after_offset
        .map(|off| hex_case.format_prefixed_pad(off, addr_width))
        .unwrap_or_else(|| "0x0".to_string());
    writeln!(
        w,
        "<div class=\"trunc-banner\" role=\"alert\"><strong>Output truncated at row cap:</strong> exported {} of {} planned rows (stopped before offset <span class=\"mono\">{at_offset}</span>). {} differing {} omitted.</div>",
        format_with_commas(plan.exported_rows),
        format_with_commas(plan.planned_rows),
        format_with_commas(plan.omitted_diff_chunks),
        if plan.omitted_diff_chunks == 1 { "chunk" } else { "chunks" }
    )
}

const REPORT_CSS: &str = r#"
:root {
  --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Helvetica, Arial, sans-serif;
  --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", "Courier New", monospace;
}

* { box-sizing: border-box; }
body {
  margin: 0;
  padding: 0 0 48px 0;
  background: var(--bg);
  color: var(--fg);
  font-family: var(--font-sans);
  font-size: 13px;
  line-height: 1.45;
}
.mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
.muted { color: var(--muted); }
.page { max-width: 1680px; margin: 0 auto; padding: 16px 20px; }

.header-top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
}
.report-header h1 {
  margin: 0;
  font-size: 18px;
  font-weight: 600;
  word-break: break-word;
  min-width: 0;
}
.report-header .arrow { color: var(--muted); margin: 0 4px; }
.generated-at {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--muted);
  opacity: 0.78;
  white-space: nowrap;
  text-align: right;
}

.summary-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
  gap: 12px;
  margin-bottom: 14px;
}
.summary-card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 10px 12px;
  min-width: 0;
}
.card-label { font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); margin-bottom: 4px; font-weight: 600; }
.card-title { font-size: 14px; font-weight: 600; margin-bottom: 4px; word-break: break-word; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.card-path { font-size: 11px; color: var(--muted); word-break: break-all; margin-bottom: 4px; }
.card-stat { font-size: 12px; margin-top: 3px; }
.card-hash { font-size: 11px; color: var(--muted); margin-top: 3px; word-break: break-all; }
.breakdown-row { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px; }

.status-badge, .kind-badge {
  display: inline-block;
  padding: 1px 7px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
}
.badge-ok { background: var(--ok-bg); color: var(--ok-fg); }
.badge-diff { background: var(--mod-bg); color: var(--mod-fg); }
.badge-warn { background: var(--warn-bg); color: var(--warn-fg); border: 1px solid var(--warn-bd); }
.badge-muted { background: var(--surface-2); color: var(--muted); border: 1px solid var(--border); }
.badge-mod { background: var(--mod-bg); color: var(--mod-fg); }
.badge-rem { background: var(--rem-bg); color: var(--rem-fg); }
.badge-add { background: var(--add-bg); color: var(--add-fg); }
.sim { font-size: 12px; color: var(--muted); font-weight: 500; }

.trunc-banner {
  background: var(--warn-bg);
  color: var(--warn-fg);
  border: 1px solid var(--warn-bd);
  border-radius: 6px;
  padding: 8px 12px;
  margin: 10px 0;
  font-size: 12px;
}

.chunk-index {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  margin-bottom: 12px;
}
.chunk-index summary {
  cursor: pointer;
  padding: 8px 12px;
  font-weight: 600;
  font-size: 12px;
  user-select: none;
}
.chunk-index-wrap { max-height: 260px; overflow: auto; border-top: 1px solid var(--border); }
.index-table { width: 100%; border-collapse: collapse; font-size: 12px; }
.index-table th, .index-table td { padding: 5px 10px; border-bottom: 1px solid var(--border); text-align: left; white-space: nowrap; }
.index-table th { background: var(--surface-2); position: sticky; top: 0; font-weight: 600; color: var(--muted); }
.index-table a { color: var(--accent); text-decoration: none; font-weight: 600; }
.index-table a:hover { text-decoration: underline; }
.index-note { padding: 6px 12px; font-size: 11px; color: var(--muted); }

.toolbar {
  position: sticky;
  top: 0;
  z-index: 20;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 6px 10px;
  margin-bottom: 10px;
  box-shadow: 0 2px 6px rgba(0, 0, 0, 0.08);
}
.tb-group { display: inline-flex; align-items: center; gap: 4px; }
.tb-nav { margin-left: auto; }
.tb-btn {
  appearance: none;
  background: var(--btn-bg);
  color: var(--btn-fg);
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 3px 9px;
  font-size: 12px;
  cursor: pointer;
  transition: background-color 0.12s ease, border-color 0.12s ease, color 0.12s ease;
}
.tb-btn:hover:not(:disabled):not(.is-active) {
  background: var(--btn-hover-bg);
  color: var(--btn-hover-fg);
}
.tb-btn.is-active {
  background: var(--btn-active-bg);
  color: var(--btn-active-fg);
  border-color: var(--btn-active-bg);
}
.tb-btn.is-active:hover:not(:disabled) {
  background: var(--btn-active-hover-bg);
  color: var(--btn-active-hover-fg);
  border-color: var(--btn-active-hover-bg);
}
.tb-btn:disabled { opacity: 0.45; cursor: not-allowed; }
.nav-status { font-family: var(--font-mono); font-size: 11px; color: var(--muted); padding: 0 4px; }
.kbd-hint { font-family: var(--font-mono); font-size: 10px; color: var(--muted); border: 1px solid var(--border); border-radius: 4px; padding: 1px 5px; }

.diff-main {
  border: 1px solid var(--border);
  border-radius: 8px;
  overflow-x: auto;
  background: var(--bg);
}
.diff-table {
  display: grid;
  grid-template-columns: max-content minmax(max-content, 1fr) minmax(max-content, 1fr);
  width: max-content;
  min-width: 100%;
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.55;
  font-variant-numeric: tabular-nums;
}
.diff-header-row, .diff-row {
  grid-column: 1 / -1;
  display: grid;
  grid-template-columns: var(--gutter-w, 10ch) 1fr 1fr;
  grid-template-columns: subgrid;
  align-items: stretch;
  border-bottom: 1px solid var(--border);
}
.diff-header-row {
  background: var(--surface-2);
  font-family: var(--font-sans);
  font-weight: 600;
  font-size: 12px;
  color: var(--muted);
}
.diff-header-row .row-gutter {
  padding: 6px 10px;
  font-family: var(--font-sans);
}
.diff-header-row .side-hdr {
  padding: 6px 10px;
  font-family: var(--font-sans);
  width: 0;
  min-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.diff-header-row .side-hdr-unified { display: none; }
.diff-header-row .side-left { border-right: 1px solid var(--border); }

.diff-row.is-diff { background: var(--row-diff-bg); }
.diff-row.active-chunk { outline: 2px solid var(--active-chunk-bd); outline-offset: -2px; }
.row-gutter {
  position: relative;
  padding: 2px 10px;
  color: var(--muted);
  background: var(--surface);
  border-right: 1px solid var(--border);
  user-select: none;
  white-space: nowrap;
}
.chunk-anchor { position: relative; top: -54px; display: inline-block; width: 0; height: 0; }
.side {
  display: flex;
  align-items: baseline;
  gap: 10px;
  padding: 2px 10px;
  min-width: 0;
  white-space: pre;
}
.side-left { border-right: 1px solid var(--border); }
.side-tag { display: none; font-weight: 700; width: 1ch; text-align: center; user-select: none; }
.side-left .side-tag { color: var(--rem-fg); }
.side-right .side-tag { color: var(--add-fg); }
.side-addr { display: none; color: var(--muted); user-select: none; }
.diff-main[data-custom-addr="true"] .side-addr { display: inline; }
.side-addr.is-eof { opacity: 0.5; }
.bytes { white-space: pre; flex-shrink: 0; }
.text {
  white-space: pre;
  border-left: 1px solid var(--border);
  padding-left: 10px;
  color: var(--fg);
  flex-shrink: 0;
}

.cell, .tcell { display: inline-block; border-radius: 2px; }
.st-mod { background: var(--mod-bg); color: var(--mod-fg); font-weight: 700; box-shadow: inset 0 -1.5px 0 var(--mod-bd); }
.st-rem { background: var(--rem-bg); color: var(--rem-fg); font-weight: 700; box-shadow: inset 0 -1.5px 0 var(--rem-bd); }
.st-add { background: var(--add-bg); color: var(--add-fg); font-weight: 700; box-shadow: inset 0 -1.5px 0 var(--add-bd); }
.st-empty { color: transparent; user-select: none; }
.cell.is-hover, .tcell.is-hover { outline: 1.5px solid var(--accent); background: var(--hover-bg); }
.cell.is-pin { outline: 2px solid var(--accent); }

.gap-row {
  grid-column: 1 / -1;
  padding: 5px 12px;
  text-align: center;
  font-family: var(--font-sans);
  font-size: 11px;
  color: var(--muted);
  background: var(--surface);
  border-bottom: 1px solid var(--border);
}

/* Unified layout */
.diff-main[data-layout="unified"] .diff-table {
  grid-template-columns: max-content minmax(max-content, 1fr);
}
.diff-main[data-layout="unified"] .diff-header-row,
.diff-main[data-layout="unified"] .diff-row {
  grid-template-columns: var(--gutter-w, 10ch) 1fr;
  grid-template-columns: subgrid;
}
.diff-main[data-layout="unified"] .diff-header-row .side-left,
.diff-main[data-layout="unified"] .diff-header-row .side-right {
  display: none;
}
.diff-main[data-layout="unified"] .diff-header-row .side-hdr-unified {
  display: block;
  grid-column: 2;
}
.diff-main[data-layout="unified"] .diff-row {
  grid-template-rows: auto auto;
}
.diff-main[data-layout="unified"] .diff-row .row-gutter { grid-column: 1; grid-row: 1 / span 2; }
.diff-main[data-layout="unified"] .diff-row .side-left { grid-column: 2; grid-row: 1; border-right: none; }
.diff-main[data-layout="unified"] .diff-row .side-right { grid-column: 2; grid-row: 2; border-top: 1px dashed var(--border); }
.diff-main[data-layout="unified"] .diff-row.is-equal { grid-template-rows: auto; }
.diff-main[data-layout="unified"] .diff-row.is-equal .row-gutter { grid-row: 1; }
.diff-main[data-layout="unified"] .diff-row.is-equal .side-right { display: none; }
.diff-main[data-layout="unified"] .side-tag { display: inline-block; }
.diff-main[data-layout="unified"] .diff-row.is-equal .side-tag { visibility: hidden; }
.diff-main[data-layout="unified"] .side-addr { display: inline; }

/* Diff rows only filter */
.diff-main[data-diff-only="true"] .diff-row.is-equal,
.diff-main[data-diff-only="true"] .gap-row {
  display: none;
}

.inspector-bar {
  position: fixed;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 30;
  background: var(--surface);
  border-top: 1px solid var(--border);
  padding: 6px 16px;
  font-family: var(--font-mono);
  font-size: 12px;
  color: var(--fg);
  white-space: nowrap;
  overflow-x: auto;
}

@media print {
  :root, html[data-theme-mode="dark"] {
    color-scheme: light;
    --bg: #ffffff;
    --surface: #f7f7f7;
    --surface-2: #eeeeee;
    --border: #bbbbbb;
    --fg: #111111;
    --muted: #444444;
    --mod-bg: #fff2b2;
    --mod-fg: #5c3c00;
    --mod-bd: #8a6000;
    --rem-bg: #ffd6d6;
    --rem-fg: #8b0000;
    --rem-bd: #8b0000;
    --add-bg: #d4f7dc;
    --add-fg: #0b5320;
    --add-bd: #0b5320;
  }
  body { padding: 0; font-size: 10px; -webkit-print-color-adjust: exact; print-color-adjust: exact; }
  .toolbar, .inspector-bar { display: none !important; }
  .diff-main { overflow: visible; border: 1px solid #999; }
  .diff-row, .gap-row { break-inside: avoid; }
  .st-mod, .st-rem, .st-add { text-decoration: underline; }
}
"#;

const JS_VIEW_TOGGLES: &str = r#"
var mainEl = document.getElementById('diff-main');
document.querySelectorAll('[data-set-layout]').forEach(function(btn) {
  btn.addEventListener('click', function() {
    var val = btn.getAttribute('data-set-layout');
    if (mainEl) mainEl.setAttribute('data-layout', val);
    document.querySelectorAll('[data-set-layout]').forEach(function(b) {
      b.classList.toggle('is-active', b === btn);
    });
  });
});
"#;

const JS_NAVIGATION: &str = r##"
var anchors = Array.prototype.slice.call(document.querySelectorAll('.chunk-anchor[data-chunk-idx]'));
var navStatus = document.getElementById('diff-nav-status');
var prevBtn = document.getElementById('btn-prev-diff');
var nextBtn = document.getElementById('btn-next-diff');
var diffOnlyBtn = document.getElementById('btn-diff-only');
var mainForNav = document.getElementById('diff-main');
var currentChunkPos = -1;

function highlightChunkPos(idx) {
  if (!anchors.length) return;
  if (idx < 0) idx = anchors.length - 1;
  if (idx >= anchors.length) idx = 0;
  currentChunkPos = idx;
  document.querySelectorAll('.diff-row.active-chunk').forEach(function(r) {
    r.classList.remove('active-chunk');
  });
  var anchor = anchors[idx];
  var row = anchor.closest('.diff-row');
  if (row) {
    row.classList.add('active-chunk');
    row.scrollIntoView({ behavior: 'smooth', block: 'center' });
  }
  if (navStatus) {
    navStatus.textContent = 'Diff ' + (idx + 1) + '/' + anchors.length;
  }
}

if (prevBtn) {
  prevBtn.addEventListener('click', function() {
    highlightChunkPos(currentChunkPos <= 0 ? anchors.length - 1 : currentChunkPos - 1);
  });
}
if (nextBtn) {
  nextBtn.addEventListener('click', function() {
    highlightChunkPos(currentChunkPos + 1);
  });
}
if (diffOnlyBtn && mainForNav) {
  diffOnlyBtn.addEventListener('click', function() {
    var next = mainForNav.getAttribute('data-diff-only') !== 'true';
    mainForNav.setAttribute('data-diff-only', next ? 'true' : 'false');
    diffOnlyBtn.classList.toggle('is-active', next);
    diffOnlyBtn.setAttribute('aria-pressed', next ? 'true' : 'false');
  });
}
document.querySelectorAll('.index-table a[href^="#chunk-"]').forEach(function(link) {
  link.addEventListener('click', function() {
    var id = link.getAttribute('href').slice(1);
    var pos = anchors.findIndex(function(a) { return a.id === id; });
    if (pos >= 0) {
      setTimeout(function() { highlightChunkPos(pos); }, 0);
    }
  });
});
document.addEventListener('keydown', function(ev) {
  if (ev.target && (ev.target.tagName === 'INPUT' || ev.target.tagName === 'TEXTAREA')) return;
  if (!anchors.length) return;
  if (ev.key === 'n' || ev.key === 'j' || (ev.key === 'F3' && !ev.shiftKey)) {
    ev.preventDefault();
    highlightChunkPos(currentChunkPos + 1);
  } else if (ev.key === 'p' || ev.key === 'k' || (ev.key === 'F3' && ev.shiftKey)) {
    ev.preventDefault();
    highlightChunkPos(currentChunkPos <= 0 ? anchors.length - 1 : currentChunkPos - 1);
  }
});
"##;

const JS_INSPECTOR: &str = r#"
var tableEl = document.getElementById('diff-table');
var inspectorEl = document.getElementById('xvw-inspector');
var pinnedRow = null;
var pinnedStart = -1;
var pinnedEnd = -1;

function clearHighlight() {
  document.querySelectorAll('.cell.is-hover, .tcell.is-hover, .cell.is-pin').forEach(function(el) {
    el.classList.remove('is-hover', 'is-pin');
  });
}

function byteInfoText(cell) {
  if (!cell) return 'EOF';
  var vAttr = cell.getAttribute('data-v');
  if (vAttr !== null) {
    var v = parseInt(vAttr, 10);
    var hex = v.toString(16).toUpperCase().padStart(2, '0');
    var bin = v.toString(2).padStart(8, '0');
    var ch = (v >= 32 && v <= 126) ? String.fromCharCode(v) : '.';
    return '0x' + hex + ' (' + v + ', 0b' + bin + ', "' + ch + '")';
  }
  var hAttr = cell.getAttribute('data-h');
  if (hAttr !== null) {
    return '[' + hAttr + ']';
  }
  return 'EOF';
}

function findCellAtCol(sideEl, col) {
  if (!sideEl) return null;
  var cells = sideEl.querySelectorAll('.cell[data-i]');
  for (var i = 0; i < cells.length; i++) {
    var s = parseInt(cells[i].getAttribute('data-i'), 10);
    var eAttr = cells[i].getAttribute('data-ie');
    var e = eAttr !== null ? parseInt(eAttr, 10) : s;
    if (col >= s && col <= e) return cells[i];
  }
  return null;
}

function inspectSpan(row, startCol, endCol, isPinned) {
  clearHighlight();
  if (!row) return;
  row.querySelectorAll('.cell[data-i]').forEach(function(c) {
    var s = parseInt(c.getAttribute('data-i'), 10);
    var eAttr = c.getAttribute('data-ie');
    var e = eAttr !== null ? parseInt(eAttr, 10) : s;
    if (s <= endCol && e >= startCol) {
      c.classList.add('is-hover');
      if (isPinned) c.classList.add('is-pin');
    }
  });
  row.querySelectorAll('.tcell[data-ti]').forEach(function(t) {
    var s = parseInt(t.getAttribute('data-ti'), 10);
    var eAttr = t.getAttribute('data-te');
    var e = eAttr !== null ? parseInt(eAttr, 10) : s;
    if (s <= endCol && e >= startCol) {
      t.classList.add('is-hover');
    }
  });
  if (!inspectorEl) return;
  var baseOff = parseInt(row.getAttribute('data-off') || '0', 10);
  var absOff = baseOff + startCol;
  var offHex = '0x' + absOff.toString(16).toUpperCase().padStart(8, '0');
  var leftCell = findCellAtCol(row.querySelector('.side-left'), startCol);
  var rightCell = findCellAtCol(row.querySelector('.side-right'), startCol);
  var msg = 'Offset: ' + offHex + ' (' + absOff + ')  |  Left: ' + byteInfoText(leftCell) + '  |  Right: ' + byteInfoText(rightCell);
  if (leftCell && rightCell) {
    var lv = leftCell.getAttribute('data-v');
    var rv = rightCell.getAttribute('data-v');
    if (lv !== null && rv !== null) {
      var lNum = parseInt(lv, 10);
      var rNum = parseInt(rv, 10);
      var delta = rNum - lNum;
      var deltaStr = (delta >= 0 ? '+' : '') + delta;
      var xorHex = (lNum ^ rNum).toString(16).toUpperCase().padStart(2, '0');
      msg += '  |  Delta: ' + deltaStr + '  XOR: 0x' + xorHex;
    }
  }
  if (isPinned) msg += '  [Pinned - Esc to clear]';
  inspectorEl.textContent = msg;
}

function targetRange(el) {
  if (!el) return null;
  var cell = el.closest('.cell[data-i]');
  if (cell) {
    var s = parseInt(cell.getAttribute('data-i'), 10);
    var eAttr = cell.getAttribute('data-ie');
    return { row: cell.closest('.diff-row'), start: s, end: eAttr !== null ? parseInt(eAttr, 10) : s };
  }
  var tcell = el.closest('.tcell[data-ti]');
  if (tcell) {
    var ts = parseInt(tcell.getAttribute('data-ti'), 10);
    var teAttr = tcell.getAttribute('data-te');
    return { row: tcell.closest('.diff-row'), start: ts, end: teAttr !== null ? parseInt(teAttr, 10) : ts };
  }
  return null;
}

if (tableEl) {
  tableEl.addEventListener('mouseover', function(ev) {
    if (pinnedRow) return;
    var info = targetRange(ev.target);
    if (info && info.row) {
      inspectSpan(info.row, info.start, info.end, false);
    }
  });
  tableEl.addEventListener('mouseout', function(ev) {
    if (pinnedRow) return;
    if (!ev.relatedTarget || !tableEl.contains(ev.relatedTarget)) {
      clearHighlight();
    }
  });
  tableEl.addEventListener('click', function(ev) {
    var info = targetRange(ev.target);
    if (info && info.row) {
      if (pinnedRow === info.row && pinnedStart === info.start && pinnedEnd === info.end) {
        pinnedRow = null;
        clearHighlight();
      } else {
        pinnedRow = info.row;
        pinnedStart = info.start;
        pinnedEnd = info.end;
        inspectSpan(pinnedRow, pinnedStart, pinnedEnd, true);
      }
    }
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key === 'Escape' && pinnedRow) {
      pinnedRow = null;
      clearHighlight();
    }
  });
}
"#;
