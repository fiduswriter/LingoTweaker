//! Where each token of a tokenized sentence sits in the sentence text.
//!
//! LanguageTool places token `n` at the sum of `String.length()` of tokens
//! `0..n` (`JLanguageTool.getRawAnalyzedSentence`). That sum counts UTF-16
//! code units, so it stays right when a tokenizer swaps one character for
//! another (U+2011 for `-`, `’` for `'`). Summing UTF-8 byte lengths instead
//! drifts after every such swap and lands inside multi-byte characters.
//! [`SourceCursor`] walks the sentence text by the same UTF-16 count and
//! returns byte ranges into it.

use std::ops::Range;

/// Java `String.length()`: the UTF-16 code units of `text`.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The byte offset in `text` of Java index `units`: the end of the first
/// character that reaches it, or the text's end.
pub fn byte_at_utf16(text: &str, units: usize) -> usize {
    let mut cursor = SourceCursor::new(text);
    cursor.advance_units(units).end
}

/// Walks a sentence text token by token, as LanguageTool counts positions.
#[derive(Debug, Clone)]
pub struct SourceCursor<'a> {
    text: &'a str,
    byte: usize,
}

impl<'a> SourceCursor<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, byte: 0 }
    }

    /// The byte range in the text of the next token: as many UTF-16 code
    /// units as `token` has, from where the previous token ended. A token
    /// that runs past the text ends at the text's end; a count that stops
    /// inside a surrogate pair takes the whole character.
    pub fn advance(&mut self, token: &str) -> Range<usize> {
        self.advance_units(utf16_len(token))
    }

    fn advance_units(&mut self, mut units: usize) -> Range<usize> {
        let start = self.byte;
        let mut end = start;
        for c in self.text[start..].chars() {
            if units == 0 {
                break;
            }
            units = units.saturating_sub(c.len_utf16());
            end += c.len_utf8();
        }
        self.byte = end;
        start..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_utf16_units() {
        assert_eq!(utf16_len("abc"), 3);
        assert_eq!(utf16_len("урок"), 4);
        assert_eq!(utf16_len("a😀"), 3);
    }

    #[test]
    fn maps_utf16_index_to_byte() {
        assert_eq!(byte_at_utf16("урок", 2), 4);
        assert_eq!(byte_at_utf16("a😀b", 3), 5);
        assert_eq!(byte_at_utf16("a😀b", 2), 5, "inside a surrogate pair");
        assert_eq!(byte_at_utf16("ab", 9), 2);
    }

    #[test]
    fn keeps_positions_after_a_swapped_character() {
        let text = "урок\u{2011}презентацію ok";
        let mut source = SourceCursor::new(text);
        let spans: Vec<&str> = ["урок", "-", "презентацію", " ", "ok"]
            .into_iter()
            .map(|token| &text[source.advance(token)])
            .collect();
        assert_eq!(spans, ["урок", "\u{2011}", "презентацію", " ", "ok"]);
    }

    #[test]
    fn stops_at_the_end_of_the_text() {
        let mut source = SourceCursor::new("ab");
        assert_eq!(source.advance("abc"), 0..2);
        assert_eq!(source.advance("d"), 2..2);
    }
}
