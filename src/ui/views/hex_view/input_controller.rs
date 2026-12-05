use super::types::EditColumn;
use crate::core::encoding::Encoding;
use crate::core::radix::DisplayRadix;
use std::ops::Range;

/// Represents buffered single-nibble hexadecimal input waiting for a second digit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingHexInput {
    pub offset: usize,
    pub digit: u8,
}

/// A resolved byte modification ready to be applied to the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexCommit {
    pub offset: usize,
    pub value: u8,
    pub replacement_range: Option<Range<usize>>,
}

/// The state transition result of feeding a hexadecimal digit to the controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HexInputResult {
    /// The first nibble was buffered; UI should display visual feedback (e.g. `1_`).
    Pending(PendingHexInput),
    /// A complete byte was formed; the commit should be applied to the document.
    Commit(HexCommit),
    /// The input was rejected (read-only document or non-hexadecimal radix).
    Ignored,
}

/// Active uncommitted IME composition (preedit) in the ASCII/text column.
///
/// Kept out of the binary document until committed so intermediate romaji/kana
/// conversion never mutates bytes, pollutes undo history, or triggers re-parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImeComposition {
    /// Uncommitted preedit string. Always non-empty while active.
    pub text: String,
    /// Selected UTF-8 byte range inside `text` (active conversion clause or caret).
    pub selected_range: Range<usize>,
}

/// Converts a UTF-16 code-unit offset to a valid UTF-8 byte offset in `text`.
pub fn utf16_offset_to_utf8(text: &str, utf16_offset: usize) -> usize {
    let mut utf16_count = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if utf16_count >= utf16_offset {
            return byte_idx;
        }
        let ch_utf16 = ch.len_utf16();
        if utf16_count + ch_utf16 > utf16_offset {
            // Offset lands inside a surrogate pair; snap cleanly to the char boundary.
            return byte_idx;
        }
        utf16_count += ch_utf16;
    }
    text.len()
}

/// Converts a UTF-8 byte offset (clamped to a char boundary) to a UTF-16 code-unit offset.
pub fn utf8_offset_to_utf16(text: &str, utf8_offset: usize) -> usize {
    let clamped = utf8_offset.min(text.len());
    let mut boundary = clamped;
    while boundary > 0 && !text.is_char_boundary(boundary) {
        boundary -= 1;
    }
    text[..boundary].encode_utf16().count()
}

/// Converts a UTF-16 code-unit range to a valid, ordered UTF-8 byte range in `text`.
pub fn utf16_range_to_utf8(text: &str, range: Range<usize>) -> Range<usize> {
    let start_u16 = range.start.min(range.end);
    let end_u16 = range.start.max(range.end);
    utf16_offset_to_utf8(text, start_u16)..utf16_offset_to_utf8(text, end_u16)
}

/// Converts a UTF-8 byte range to a UTF-16 code-unit range in `text`.
pub fn utf8_range_to_utf16(text: &str, range: Range<usize>) -> Range<usize> {
    let start_u8 = range.start.min(range.end);
    let end_u8 = range.start.max(range.end);
    utf8_offset_to_utf16(text, start_u8)..utf8_offset_to_utf16(text, end_u8)
}

/// Manages active column state and multi-step hexadecimal/ASCII input buffering.
///
/// This is a pure, framework-independent state machine with zero GPUI or Editor dependencies.
#[derive(Default, Debug, Clone)]
pub struct InputController {
    active_column: EditColumn,
    pending: Option<PendingHexInput>,
    pending_range: Option<Range<usize>>,
    /// When the user clicks the second (low) hex digit of a byte in Overwrite mode,
    /// stores `(offset, original_byte)` so the next typed digit replaces only the low nibble
    /// while moving away or cancelling leaves the byte untouched.
    low_nibble_target: Option<(usize, u8)>,
    /// Active uncommitted IME composition (preedit) in the ASCII/text column.
    ime_composition: Option<ImeComposition>,
}

impl InputController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_column(&self) -> EditColumn {
        self.active_column
    }

    pub fn set_active_column(&mut self, column: EditColumn) {
        self.active_column = column;
    }

    pub fn is_hex(&self) -> bool {
        self.active_column == EditColumn::Hex
    }

    pub fn is_ascii(&self) -> bool {
        self.active_column == EditColumn::Ascii
    }

    pub fn pending_hex_digit(&self) -> Option<(usize, u8)> {
        self.pending.map(|p| (p.offset, p.digit))
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn low_nibble_offset(&self) -> Option<usize> {
        self.low_nibble_target.map(|(offset, _)| offset)
    }

    pub fn set_low_nibble_target(&mut self, offset: usize, original_byte: u8) {
        self.pending = None;
        self.pending_range = None;
        self.low_nibble_target = Some((offset, original_byte));
    }

    pub fn clear_pending(&mut self) {
        self.pending = None;
        self.pending_range = None;
        self.low_nibble_target = None;
    }

    /// Cancels any pending input or low-nibble focus and returns `true` if one was active.
    pub fn cancel_pending(&mut self) -> bool {
        let had_pending = self.pending.is_some() || self.low_nibble_target.is_some();
        self.clear_pending();
        had_pending
    }

    /// Handles a hexadecimal digit input.
    pub fn handle_hex_digit(
        &mut self,
        digit: u8,
        cursor_offset: usize,
        selected_range: Option<Range<usize>>,
        is_read_only: bool,
        radix: DisplayRadix,
    ) -> HexInputResult {
        if radix != DisplayRadix::Hexadecimal || is_read_only {
            return HexInputResult::Ignored;
        }

        if selected_range.is_none()
            && let Some((target_offset, original_byte)) = self.low_nibble_target.take()
            && target_offset == cursor_offset
        {
            let value = (original_byte & 0xF0) | (digit & 0x0F);
            return HexInputResult::Commit(HexCommit {
                offset: target_offset,
                value,
                replacement_range: None,
            });
        }
        self.low_nibble_target = None;

        let target_pos = if let Some(range) = selected_range {
            self.pending_range = Some(range.clone());
            self.pending = None;
            range.start
        } else {
            cursor_offset
        };

        if self.pending.as_ref().map(|p| p.offset) != Some(target_pos) {
            let pending = PendingHexInput { offset: target_pos, digit };
            self.pending = Some(pending);
            HexInputResult::Pending(pending)
        } else {
            let high = self.pending.take().map(|p| p.digit).unwrap_or(0);
            let value = (high << 4) | digit;
            let replacement_range = self.pending_range.take();
            HexInputResult::Commit(HexCommit {
                offset: target_pos,
                value,
                replacement_range,
            })
        }
    }

    /// Commits a pending single digit padded with leading zero (e.g. `'a'` -> `0x0A`),
    /// as triggered by navigation away from the byte (HexEd.it style).
    /// Moving away from an untyped low-nibble target simply clears it without modifying the byte.
    pub fn commit_pending_with_zero(&mut self, radix: DisplayRadix, is_read_only: bool) -> Option<HexCommit> {
        self.low_nibble_target = None;
        if radix != DisplayRadix::Hexadecimal || is_read_only {
            self.clear_pending();
            return None;
        }

        let pending = self.pending.take()?;
        let replacement_range = self.pending_range.take();
        Some(HexCommit {
            offset: pending.offset,
            value: pending.digit,
            replacement_range,
        })
    }

    /// Validates and encodes committed text in the ASCII/text column using `encoding`.
    ///
    /// Rejects control characters and read-only documents.
    pub fn encode_ascii_text(&mut self, text: &str, encoding: Encoding, is_read_only: bool) -> Option<Vec<u8>> {
        if is_read_only || text.is_empty() || text.chars().any(char::is_control) {
            return None;
        }
        self.clear_pending();
        encoding.encode_str(text)
    }

    pub fn ime_composition(&self) -> Option<&ImeComposition> {
        self.ime_composition.as_ref()
    }

    pub fn has_ime_composition(&self) -> bool {
        self.ime_composition.is_some()
    }

    /// Clears any active uncommitted IME composition and returns `true` if one was active.
    pub fn clear_ime_composition(&mut self) -> bool {
        self.ime_composition.take().is_some()
    }

    /// Returns the marked text range in UTF-16 code units, or `None` when not composing.
    pub fn ime_marked_range_utf16(&self) -> Option<Range<usize>> {
        self.ime_composition.as_ref().map(|comp| 0..comp.text.encode_utf16().count())
    }

    /// Returns the selected range within the active IME composition in UTF-16 code units.
    pub fn ime_selected_range_utf16(&self) -> Range<usize> {
        self.ime_composition
            .as_ref()
            .map(|comp| utf8_range_to_utf16(&comp.text, comp.selected_range.clone()))
            .unwrap_or(0..0)
    }

    /// Returns the length of the active IME composition in UTF-16 code units.
    pub fn ime_text_length_utf16(&self) -> usize {
        self.ime_composition.as_ref().map(|comp| comp.text.encode_utf16().count()).unwrap_or(0)
    }

    /// Reads a UTF-16 range from the active IME composition, returning the slice and adjusted UTF-16 range.
    pub fn ime_text_for_range_utf16(&self, range_utf16: Range<usize>) -> (String, Range<usize>) {
        let text = self.ime_composition.as_ref().map(|comp| comp.text.as_str()).unwrap_or("");
        let utf8_range = utf16_range_to_utf8(text, range_utf16);
        let adjusted = utf8_range_to_utf16(text, utf8_range.clone());
        (text[utf8_range].to_string(), adjusted)
    }

    /// Updates the selection inside the active IME composition from a UTF-16 range.
    pub fn set_ime_selected_range_utf16(&mut self, range_utf16: Range<usize>) {
        if let Some(comp) = self.ime_composition.as_mut() {
            comp.selected_range = utf16_range_to_utf8(&comp.text, range_utf16);
        }
    }

    /// Updates or cancels the uncommitted IME marked text (corresponding to `setMarkedText`).
    ///
    /// `new_selected_range_utf16` is relative to `new_text`, matching `NSTextInputClient` / GPUI semantics.
    pub fn replace_and_mark_ime_text(&mut self, range_utf16: Option<Range<usize>>, new_text: &str, new_selected_range_utf16: Option<Range<usize>>) {
        self.clear_pending();
        let mut buf = self.ime_composition.as_ref().map(|comp| comp.text.clone()).unwrap_or_default();
        let replace_utf8 = match range_utf16 {
            Some(r) => utf16_range_to_utf8(&buf, r),
            None => 0..buf.len(),
        };
        let insert_start = replace_utf8.start;
        buf.replace_range(replace_utf8, new_text);

        if buf.is_empty() {
            self.ime_composition = None;
            return;
        }

        let selected_range = new_selected_range_utf16
            .map(|r| {
                let local = utf16_range_to_utf8(new_text, r);
                let start = (insert_start + local.start).min(buf.len());
                let end = (insert_start + local.end).min(buf.len());
                start..end
            })
            .unwrap_or_else(|| {
                let end = (insert_start + new_text.len()).min(buf.len());
                end..end
            });

        self.ime_composition = Some(ImeComposition { text: buf, selected_range });
    }

    /// Finalizes text replacement (corresponding to `insertText`), clearing any active IME composition
    /// and returning the full text to commit to the document.
    pub fn commit_ime_text(&mut self, range_utf16: Option<Range<usize>>, new_text: &str) -> String {
        self.clear_pending();
        if let Some(comp) = self.ime_composition.take() {
            let mut buf = comp.text;
            let replace_utf8 = match range_utf16 {
                Some(r) => utf16_range_to_utf8(&buf, r),
                None => 0..buf.len(),
            };
            buf.replace_range(replace_utf8, new_text);
            buf
        } else {
            new_text.to_string()
        }
    }

    /// Unmarks the active IME composition (corresponding to `unmarkText`), returning its text to commit.
    pub fn unmark_ime_text(&mut self) -> Option<String> {
        self.ime_composition.take().map(|comp| comp.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_low_nibble_target_edits_low_nibble_and_cancels_cleanly() {
        let mut input = InputController::new();
        input.set_low_nibble_target(4, 0xAB);
        assert_eq!(input.low_nibble_offset(), Some(4));
        assert!(!input.has_pending());

        // Typing '5' commits 0xA5 immediately
        let res = input.handle_hex_digit(0x05, 4, None, false, DisplayRadix::Hexadecimal);
        assert_eq!(
            res,
            HexInputResult::Commit(HexCommit {
                offset: 4,
                value: 0xA5,
                replacement_range: None,
            })
        );
        assert_eq!(input.low_nibble_offset(), None);

        // Moving away without typing does NOT emit a commit
        input.set_low_nibble_target(4, 0xAB);
        assert_eq!(input.commit_pending_with_zero(DisplayRadix::Hexadecimal, false), None);
        assert_eq!(input.low_nibble_offset(), None);
    }

    #[test]
    fn test_utf16_utf8_conversions_japanese_and_surrogate_pairs() {
        let text = "Aに🦀本";
        // UTF-16 units: 'A'(1) + 'に'(1) + '🦀'(2) + '本'(1) = 5
        // UTF-8 bytes:  'A'(1) + 'に'(3) + '🦀'(4) + '本'(3) = 11
        assert_eq!(utf16_offset_to_utf8(text, 0), 0);
        assert_eq!(utf16_offset_to_utf8(text, 1), 1);
        assert_eq!(utf16_offset_to_utf8(text, 2), 4);
        // Inside surrogate pair snaps safely to char boundary
        assert_eq!(utf16_offset_to_utf8(text, 3), 4);
        assert_eq!(utf16_offset_to_utf8(text, 4), 8);
        assert_eq!(utf16_offset_to_utf8(text, 5), 11);
        assert_eq!(utf16_offset_to_utf8(text, 99), 11);

        assert_eq!(utf8_offset_to_utf16(text, 0), 0);
        assert_eq!(utf8_offset_to_utf16(text, 1), 1);
        assert_eq!(utf8_offset_to_utf16(text, 4), 2);
        assert_eq!(utf8_offset_to_utf16(text, 8), 4);
        assert_eq!(utf8_offset_to_utf16(text, 11), 5);
        // Mid-char byte offset snaps safely backward
        assert_eq!(utf8_offset_to_utf16(text, 6), 2);
    }

    #[test]
    fn test_ime_composition_mark_convert_and_commit() {
        let mut input = InputController::new();
        assert!(!input.has_ime_composition());
        assert_eq!(input.ime_marked_range_utf16(), None);
        assert_eq!(input.ime_selected_range_utf16(), 0..0);

        // Start composing "にほんご"
        input.replace_and_mark_ime_text(None, "にほんご", Some(4..4));
        assert!(input.has_ime_composition());
        assert_eq!(input.ime_marked_range_utf16(), Some(0..4));
        assert_eq!(input.ime_selected_range_utf16(), 4..4);
        assert_eq!(input.ime_text_length_utf16(), 4);

        // Convert with clause selection on "日本" (UTF-16 0..2)
        input.replace_and_mark_ime_text(None, "日本語", Some(0..2));
        assert_eq!(input.ime_marked_range_utf16(), Some(0..3));
        assert_eq!(input.ime_selected_range_utf16(), 0..2);
        let (slice, adjusted) = input.ime_text_for_range_utf16(0..2);
        assert_eq!(slice, "日本");
        assert_eq!(adjusted, 0..2);

        // Commit via replace_text_in_range
        let committed = input.commit_ime_text(None, "日本語");
        assert_eq!(committed, "日本語");
        assert!(!input.has_ime_composition());
        assert_eq!(input.ime_marked_range_utf16(), None);
    }

    #[test]
    fn test_ime_composition_cancel_and_unmark() {
        let mut input = InputController::new();
        input.replace_and_mark_ime_text(None, "に", Some(1..1));
        assert!(input.has_ime_composition());

        // Empty marked text cancels composition
        input.replace_and_mark_ime_text(None, "", None);
        assert!(!input.has_ime_composition());
        assert_eq!(input.unmark_ime_text(), None);

        // unmark_text returns active preedit for commit
        input.replace_and_mark_ime_text(None, "漢字", None);
        assert_eq!(input.unmark_ime_text(), Some("漢字".to_string()));
        assert!(!input.has_ime_composition());
    }

    #[test]
    fn test_encode_ascii_text_japanese_encodings() {
        let mut input = InputController::new();
        assert_eq!(input.encode_ascii_text("日本語", Encoding::Utf8, false), Some("日本語".as_bytes().to_vec()));
        assert_eq!(input.encode_ascii_text("日本", Encoding::ShiftJis, false), Some(vec![0x93, 0xFA, 0x96, 0x7B]));
        assert_eq!(input.encode_ascii_text("日本", Encoding::EucJp, false), Some(vec![0xC6, 0xFC, 0xCB, 0xDC]));
        assert_eq!(input.encode_ascii_text("あ", Encoding::Utf16Le, false), Some(vec![0x42, 0x30]));
        assert_eq!(input.encode_ascii_text("あ", Encoding::Utf16Be, false), Some(vec![0x30, 0x42]));
        assert_eq!(input.encode_ascii_text("日本語", Encoding::Ascii, false), None);
        assert_eq!(input.encode_ascii_text("日本語", Encoding::Utf8, true), None);
        assert_eq!(input.encode_ascii_text("a\nb", Encoding::Utf8, false), None);
        assert_eq!(input.encode_ascii_text("", Encoding::Utf8, false), None);
    }
}
