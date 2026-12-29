//! Source identity: half-open byte spans and the line-start index.
//!
//! Every M1 location is a one-based line and Unicode scalar column. The
//! types here sit beside those locations: a [`Span`] names a half-open byte
//! range `[start, end)` in one UTF-8 source text, and a [`LineIndex`] maps a
//! byte offset back to the same one-based `Location` the lexer counts,
//! without rescanning the text for every lookup.

use crate::diag::Location;

/// A half-open byte range `[start, end)` in one UTF-8 source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Byte offset of the first byte, counted from the start of the source.
    pub start: usize,
    /// Byte offset one past the last byte. Equal to `start` for a zero-width
    /// span such as the end-of-file token.
    pub end: usize,
}

impl Span {
    /// Creates the span covering `[start, end)`.
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Creates the zero-width span at `offset`.
    pub const fn empty(offset: usize) -> Self {
        Self {
            start: offset,
            end: offset,
        }
    }

    /// Number of bytes the span covers, or zero for a span whose `start` is
    /// past its `end`.
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Whether the span covers no bytes.
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The byte offset of every line start in one source text, in ascending
/// order, together with the text it indexes. A line feed ends its line, so
/// the next entry is the offset just past each `\n`; CRLF is one line break
/// and only its `\n` starts a line.
#[derive(Debug, Clone)]
pub struct LineIndex<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    /// Builds the line-start table from `source`. The first line always
    /// starts at byte zero; a trailing line feed opens a final, empty line.
    pub fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        for (offset, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(offset + 1);
            }
        }
        Self { source, starts }
    }

    /// The one-based line and scalar column of `offset`, counted the way the
    /// lexer counts (REQ-001, REQ-002): the line counts line feeds, the
    /// column counts Unicode scalar values from the line start, and a tab is
    /// one column. An offset past the end of the source is clamped to its
    /// length, and an offset inside a multibyte character reports the column
    /// of that character.
    pub fn location(&self, offset: usize) -> Location {
        let offset = offset.min(self.source.len());
        let line = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.starts[line];
        let mut column = 1u64;
        let mut consumed = 0usize;
        for ch in self.source[line_start..].chars() {
            if consumed + ch.len_utf8() > offset - line_start {
                break;
            }
            consumed += ch.len_utf8();
            column = column.saturating_add(1);
        }
        Location::new((line as u64).saturating_add(1), column)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every token's span slices exactly the token's text out of the source,
    // across CRLF line breaks, tabs and multibyte identifiers, and the
    // end-of-file span is a zero-width range at the end of the source.
    #[test]
    fn token_spans_cover_the_source_text() {
        let source = "fn 温度( ) {\r\n\tlet 值 = \"a\";\r\n}\r\n";
        let tokens = crate::lexer::lex(source).expect("source lexes");
        let texts: Vec<&str> = tokens
            .iter()
            .map(|token| &source[token.span.start..token.span.end])
            .collect();
        assert_eq!(
            texts,
            vec![
                "fn", "温度", "(", ")", "{", "let", "值", "=", "\"a\"", ";", "}", ""
            ]
        );
        let eof = tokens.last().expect("at least the end-of-file token");
        assert_eq!(eof.kind, crate::lexer::TokenKind::Eof);
        assert!(eof.span.is_empty());
        assert_eq!(eof.span.start, source.len());
        // The CRLF line break and the tab are gaps between token spans.
        let let_token = tokens
            .iter()
            .find(|token| token.kind == crate::lexer::TokenKind::Let)
            .expect("a let token");
        assert_eq!(let_token.span.len(), 3);
        assert!(source[let_token.span.start..].starts_with("let "));
    }

    // The line index reproduces the lexer's own one-based locations for every
    // token, including after tabs, CRLF line breaks and multibyte characters,
    // and at end of file.
    #[test]
    fn line_index_matches_lexer_locations() {
        for source in [
            "fn main() {\n    let x = 1;\n}\n",
            "fn main() {\r\n\tprint(\"中\", 1 / 0);\r\n}\r\n",
            "let 温度 = 1;\r\n",
            "let 温度 = 1;",
            "let 温度 = 1;\r",
            "fn main() { }",
            "fn main() {\n}\n",
            "\n\n\n",
            "",
        ] {
            let index = LineIndex::new(source);
            let tokens = crate::lexer::lex(source).expect("source lexes");
            for token in &tokens {
                assert_eq!(
                    index.location(token.span.start),
                    token.location,
                    "token start in {source:?}"
                );
            }
            // The end of the input is a valid offset: the start of the
            // end-of-file token.
            let eof = tokens.last().expect("at least EOF");
            assert_eq!(
                index.location(eof.span.start),
                eof.location,
                "end of input in {source:?}"
            );
        }
    }

    // Offsets inside a line and at both ends of the source clamp and round
    // to the counts REQ-002 defines: a tab is one column and a multibyte
    // character is one column, not its byte length.
    #[test]
    fn line_index_counts_scalar_columns() {
        let source = "a\tb中\nxy";
        let index = LineIndex::new(source);
        assert_eq!(index.location(0), Location::new(1, 1));
        assert_eq!(index.location(1), Location::new(1, 2));
        assert_eq!(index.location(2), Location::new(1, 3));
        // Byte 3 is the first byte of `中` (three bytes long); bytes 4 and 5
        // are inside it and report the same column the character sits at.
        assert_eq!(index.location(3), Location::new(1, 4));
        assert_eq!(index.location(4), Location::new(1, 4));
        assert_eq!(index.location(5), Location::new(1, 4));
        assert_eq!(index.location(6), Location::new(1, 5));
        assert_eq!(index.location(7), Location::new(2, 1));
        assert_eq!(index.location(source.len()), Location::new(2, 3));
        // An offset past the end clamps to the last position.
        assert_eq!(index.location(source.len() + 5), Location::new(2, 3));
    }
}
