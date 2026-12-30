//! Lexical analysis: source text to tokens.
//!
//! The rules are specified in `docs/spec/lexical.md`. The lexer reports the
//! first lexical error as a [`Diagnostic`] and otherwise returns a token list
//! ending with [`TokenKind::Eof`].

use crate::diag::{Diagnostic, Location, codes};
use crate::edition::Edition;
use crate::source::Span;

/// The lexical category of a token. Literal tokens carry their decoded value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// Keyword `fn`.
    Fn,
    /// Keyword `let`.
    Let,
    /// Keyword `mut`.
    Mut,
    /// Keyword `if`.
    If,
    /// Keyword `else`.
    Else,
    /// Keyword `while`.
    While,
    /// Keyword `loop`.
    Loop,
    /// Keyword `return`.
    Return,
    /// Keyword `break`.
    Break,
    /// Keyword `continue`.
    Continue,
    /// Keyword `print`.
    Print,
    /// Keyword `true`.
    True,
    /// Keyword `false`.
    False,
    /// Keyword `Int`.
    IntType,
    /// Keyword `Bool`.
    BoolType,
    /// An identifier, including `_`.
    Ident(String),
    /// An integer literal within the `Int` range.
    IntLit(i64),
    /// A string literal, decoded to its bytes.
    StrLit(Vec<u8>),
    /// `->`.
    Arrow,
    /// `==`.
    EqEq,
    /// `!=`.
    NotEq,
    /// `<=`.
    Le,
    /// `>=`.
    Ge,
    /// `&&`.
    AndAnd,
    /// `||`.
    OrOr,
    /// `+`.
    Plus,
    /// `-`.
    Minus,
    /// `*`.
    Star,
    /// `/`.
    Slash,
    /// `%`.
    Percent,
    /// `<`.
    Lt,
    /// `>`.
    Gt,
    /// `!`.
    Bang,
    /// `=`.
    Eq,
    /// `(`.
    LParen,
    /// `)`.
    RParen,
    /// `{`.
    LBrace,
    /// `}`.
    RBrace,
    /// `,`.
    Comma,
    /// `;`.
    Semicolon,
    /// `:`.
    Colon,
    /// `::` (M2 edition only; M1 lexes two `:` tokens).
    DoubleColon,
    /// `=>` (M2 edition only; M1 lexes `=` then `>`).
    FatArrow,
    /// `.` (M2 edition only; the M1 lexer reports it as E0101).
    Dot,
    /// `?` (M2 edition only; the M1 lexer reports it as E0101).
    Question,
    /// End of input.
    Eof,
}

/// A token with the one-based location of its first character and the
/// half-open byte span it covers in the source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// What kind of token this is.
    pub kind: TokenKind,
    /// Location of the first character of the token.
    pub location: Location,
    /// The bytes of the token itself: from its first byte up to, not
    /// including, the byte after its last one. The end-of-file token has a
    /// zero-width span at the end of the source.
    pub span: Span,
}

/// The lexical category of a trivia item: text between tokens that carries
/// no syntax, kept so a formatter can reproduce and rewrite the original
/// spacing and comments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriviaKind {
    /// A run of spaces, tabs, CR and LF characters between tokens.
    Whitespace,
    /// A `//` comment from its first `/` up to, not including, the line
    /// feed that ends it (or the end of the source).
    LineComment,
}

/// One trivia item with the half-open byte span it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trivia {
    /// What kind of trivia this is.
    pub kind: TriviaKind,
    /// The bytes of the item: from its first byte up to, not including, the
    /// byte after its last one.
    pub span: Span,
}

/// The tokens of a source text and the trivia between them, in source order.
///
/// Every byte of the source appears in exactly one token span or one trivia
/// span, and the spans never overlap, so concatenating the two lists in
/// offset order reproduces the source text byte for byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lexed {
    /// The tokens, ending with the zero-width `Eof` token.
    pub tokens: Vec<Token>,
    /// The whitespace and line comments between the tokens.
    pub trivia: Vec<Trivia>,
}

/// Returns a short source-like spelling of a token for use in parser
/// messages, for example `` `}` `` or ``identifier `x` ``.
pub fn describe(kind: &TokenKind) -> String {
    let fixed = match kind {
        TokenKind::Fn => "`fn`",
        TokenKind::Let => "`let`",
        TokenKind::Mut => "`mut`",
        TokenKind::If => "`if`",
        TokenKind::Else => "`else`",
        TokenKind::While => "`while`",
        TokenKind::Loop => "`loop`",
        TokenKind::Return => "`return`",
        TokenKind::Break => "`break`",
        TokenKind::Continue => "`continue`",
        TokenKind::Print => "`print`",
        TokenKind::True => "`true`",
        TokenKind::False => "`false`",
        TokenKind::IntType => "`Int`",
        TokenKind::BoolType => "`Bool`",
        TokenKind::Ident(name) => return format!("identifier `{name}`"),
        TokenKind::IntLit(value) => return format!("integer `{value}`"),
        TokenKind::StrLit(_) => "a string literal",
        TokenKind::Arrow => "`->`",
        TokenKind::EqEq => "`==`",
        TokenKind::NotEq => "`!=`",
        TokenKind::Le => "`<=`",
        TokenKind::Ge => "`>=`",
        TokenKind::AndAnd => "`&&`",
        TokenKind::OrOr => "`||`",
        TokenKind::Plus => "`+`",
        TokenKind::Minus => "`-`",
        TokenKind::Star => "`*`",
        TokenKind::Slash => "`/`",
        TokenKind::Percent => "`%`",
        TokenKind::Lt => "`<`",
        TokenKind::Gt => "`>`",
        TokenKind::Bang => "`!`",
        TokenKind::Eq => "`=`",
        TokenKind::LParen => "`(`",
        TokenKind::RParen => "`)`",
        TokenKind::LBrace => "`{`",
        TokenKind::RBrace => "`}`",
        TokenKind::Comma => "`,`",
        TokenKind::Semicolon => "`;`",
        TokenKind::Colon => "`:`",
        TokenKind::DoubleColon => "`::`",
        TokenKind::FatArrow => "`=>`",
        TokenKind::Dot => "`.`",
        TokenKind::Question => "`?`",
        TokenKind::Eof => "end of file",
    };
    fixed.to_string()
}

/// Lexes `source` into tokens, ending with [`TokenKind::Eof`].
///
/// Returns the first lexical error. Line and column numbers count Unicode
/// scalar values; line feeds increment the line and reset the column.
///
/// The ordinary compilation path does not keep the whitespace and comments:
/// skipping them still validates the characters (an unterminated string is
/// reported in the same order), but no trivia item is allocated. Use
/// [`lex_with_trivia`] when the text between the tokens is needed.
pub fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    lex_core(source, false, Edition::M1).map(|lexed| lexed.tokens)
}

/// Lexes `source` into tokens under one explicit language edition, ending
/// with [`TokenKind::Eof`].
///
/// The M1 edition is [`lex`]. The M2 edition also lexes `.` as
/// [`TokenKind::Dot`] for record field access; the M1 edition keeps reporting
/// it as an unexpected character (E0101). Every other token and error is the
/// same in both editions.
pub fn lex_with_edition(source: &str, edition: Edition) -> Result<Vec<Token>, Diagnostic> {
    lex_core(source, false, edition).map(|lexed| lexed.tokens)
}

/// Lexes `source` into tokens together with the whitespace and line comments
/// between them, in source order.
///
/// The token list and the first returned error are identical to [`lex`];
/// the trivia list adds the text `lex` drops, so a formatter can reproduce
/// the original source from the two lists. Like `lex`, it reports the first
/// lexical error and stops there.
pub fn lex_with_trivia(source: &str) -> Result<Lexed, Diagnostic> {
    lex_core(source, true, Edition::M1)
}

/// The shared lexer loop. `collect_trivia` decides whether the whitespace and
/// comment spans are recorded: `lex` passes `false` so the ordinary build
/// allocates no trivia list, while `lex_with_trivia` keeps every span. Both
/// modes produce the same token list and the same first error.
fn lex_core(source: &str, collect_trivia: bool, edition: Edition) -> Result<Lexed, Diagnostic> {
    let mut lexer = Lexer {
        chars: source.chars().collect(),
        index: 0,
        byte: 0,
        line: 1,
        column: 1,
    };
    let mut tokens = Vec::new();
    let mut trivia = Vec::new();
    loop {
        if collect_trivia {
            lexer.skip_trivia(&mut trivia);
        } else {
            lexer.skip_trivia_only();
        }
        let location = lexer.location();
        let start = lexer.byte;
        let Some(ch) = lexer.peek(0) else {
            tokens.push(Token {
                kind: TokenKind::Eof,
                location,
                span: Span::empty(start),
            });
            return Ok(Lexed { tokens, trivia });
        };
        let kind = lexer.token(ch, location, edition)?;
        tokens.push(Token {
            kind,
            location,
            span: Span::new(start, lexer.byte),
        });
    }
}

struct Lexer {
    chars: Vec<char>,
    index: usize,
    /// Byte offset in the source text of the character at `index`.
    byte: usize,
    line: u64,
    column: u64,
}

impl Lexer {
    fn location(&self) -> Location {
        Location::new(self.line, self.column)
    }

    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.index + offset).copied()
    }

    /// Advances one character and updates the position. A line feed starts a
    /// new line; every other character advances the column. The counters
    /// saturate at the largest value instead of wrapping, so a position is
    /// always one-based.
    fn bump(&mut self) -> Option<char> {
        let ch = self.peek(0)?;
        self.index += 1;
        self.byte += ch.len_utf8();
        if ch == '\n' {
            self.line = self.line.saturating_add(1);
            self.column = 1;
        } else {
            self.column = self.column.saturating_add(1);
        }
        Some(ch)
    }

    /// Skips whitespace and line comments, recording each run in `trivia`:
    /// a maximal run of whitespace is one `Whitespace` item, and a `//`
    /// comment is one `LineComment` item that stops before the line feed
    /// ending its line, which then opens the next whitespace item.
    fn skip_trivia(&mut self, trivia: &mut Vec<Trivia>) {
        loop {
            let start = self.byte;
            match self.peek(0) {
                Some(' ' | '\t' | '\r' | '\n') => {
                    while matches!(self.peek(0), Some(' ' | '\t' | '\r' | '\n')) {
                        self.bump();
                    }
                    trivia.push(Trivia {
                        kind: TriviaKind::Whitespace,
                        span: Span::new(start, self.byte),
                    });
                }
                Some('/') if self.peek(1) == Some('/') => {
                    while let Some(ch) = self.peek(0) {
                        if ch == '\n' {
                            break;
                        }
                        self.bump();
                    }
                    trivia.push(Trivia {
                        kind: TriviaKind::LineComment,
                        span: Span::new(start, self.byte),
                    });
                }
                _ => return,
            }
        }
    }

    /// Skips whitespace and line comments without recording them, for the
    /// ordinary `lex` path. The same characters are consumed as in
    /// `skip_trivia`, so the token positions and errors are identical, but no
    /// trivia item is allocated.
    fn skip_trivia_only(&mut self) {
        loop {
            match self.peek(0) {
                Some(' ' | '\t' | '\r' | '\n') => {
                    while matches!(self.peek(0), Some(' ' | '\t' | '\r' | '\n')) {
                        self.bump();
                    }
                }
                Some('/') if self.peek(1) == Some('/') => {
                    while let Some(ch) = self.peek(0) {
                        if ch == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                _ => return,
            }
        }
    }

    fn token(
        &mut self,
        ch: char,
        start: Location,
        edition: Edition,
    ) -> Result<TokenKind, Diagnostic> {
        if ch == '"' {
            return self.string(start);
        }
        if ch.is_ascii_digit() {
            return self.integer(start);
        }
        if is_ident_start(ch) {
            let mut name = String::new();
            while let Some(c) = self.peek(0) {
                if !is_ident_continue(c) {
                    break;
                }
                name.push(c);
                self.bump();
            }
            return Ok(keyword_or_ident(name));
        }
        // Two-character operators, longest match first.
        let next = self.peek(1);
        let two = match (ch, next) {
            ('-', Some('>')) => Some((TokenKind::Arrow, 2)),
            ('=', Some('=')) => Some((TokenKind::EqEq, 2)),
            ('!', Some('=')) => Some((TokenKind::NotEq, 2)),
            ('<', Some('=')) => Some((TokenKind::Le, 2)),
            ('>', Some('=')) => Some((TokenKind::Ge, 2)),
            ('&', Some('&')) => Some((TokenKind::AndAnd, 2)),
            ('|', Some('|')) => Some((TokenKind::OrOr, 2)),
            (':', Some(':')) if edition == Edition::M2 => Some((TokenKind::DoubleColon, 2)),
            ('=', Some('>')) if edition == Edition::M2 => Some((TokenKind::FatArrow, 2)),
            _ => None,
        };
        if let Some((kind, count)) = two {
            for _ in 0..count {
                self.bump();
            }
            return Ok(kind);
        }
        let one = match ch {
            '+' => Some(TokenKind::Plus),
            '-' => Some(TokenKind::Minus),
            '*' => Some(TokenKind::Star),
            '/' => Some(TokenKind::Slash),
            '%' => Some(TokenKind::Percent),
            '<' => Some(TokenKind::Lt),
            '>' => Some(TokenKind::Gt),
            '!' => Some(TokenKind::Bang),
            '=' => Some(TokenKind::Eq),
            '(' => Some(TokenKind::LParen),
            ')' => Some(TokenKind::RParen),
            '{' => Some(TokenKind::LBrace),
            '}' => Some(TokenKind::RBrace),
            ',' => Some(TokenKind::Comma),
            ';' => Some(TokenKind::Semicolon),
            ':' => Some(TokenKind::Colon),
            '.' if edition == Edition::M2 => Some(TokenKind::Dot),
            '?' if edition == Edition::M2 => Some(TokenKind::Question),
            _ => None,
        };
        if let Some(kind) = one {
            self.bump();
            return Ok(kind);
        }
        Err(Diagnostic::new(
            codes::E0101,
            start,
            format!("unexpected character `{}`", ch.escape_debug()),
            "this character is not part of a Reef token, a string literal, or a comment.",
            "remove the character, or put the text in a string literal or a `//` comment.",
        ))
    }

    fn integer(&mut self, start: Location) -> Result<TokenKind, Diagnostic> {
        let mut digits = String::new();
        while let Some(ch) = self.peek(0) {
            if ch.is_ascii_digit() {
                digits.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        if let Some(ch) = self.peek(0)
            && is_ident_continue(ch)
        {
            // Consume the remaining word so the message can show it.
            let mut suffix = String::new();
            while let Some(c) = self.peek(0) {
                if !is_ident_continue(c) {
                    break;
                }
                suffix.push(c);
                self.bump();
            }
            let word = format!("{digits}{suffix}");
            // A suffix can start a new name only when its first character
            // can begin an identifier: a Unicode digit such as U+0662 or
            // a reserved word such as `fn` cannot (`1 + ٢` is E0101 and
            // `1 + fn` does not parse), so those suffix characters must be
            // removed or the number rewritten as decimal.
            // An out-of-range digit string with an identifier suffix fails
            // both the range rule and the suffix rule; its help names an
            // in-range number first.
            let suffix_can_start_name = suffix.chars().next().is_some_and(is_ident_start)
                && !matches!(
                    suffix.as_str(),
                    "fn" | "let"
                        | "mut"
                        | "if"
                        | "else"
                        | "while"
                        | "loop"
                        | "return"
                        | "break"
                        | "continue"
                        | "print"
                        | "true"
                        | "false"
                        | "Int"
                        | "Bool"
                );
            let out_of_range = digits.parse::<i64>().is_err();
            let help = match (out_of_range, suffix_can_start_name) {
                (true, true) => {
                    "the digits are also above 9223372036854775807; write an in-range number, then remove the suffix or put an operator before the name."
                }
                (true, false) => {
                    "the digits are also above 9223372036854775807; write an in-range decimal number without the following characters."
                }
                (false, true) => {
                    "write the number on its own, or put an operator between the number and the following name."
                }
                (false, false) => {
                    "write the number on its own and remove the following characters, or rewrite it as a decimal number."
                }
            };
            return Err(Diagnostic::new(
                codes::E0105,
                start,
                format!("invalid integer literal `{word}`"),
                "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
                help,
            ));
        }
        match digits.parse::<i64>() {
            Ok(value) => Ok(TokenKind::IntLit(value)),
            Err(_) => Err(Diagnostic::new(
                codes::E0104,
                start,
                format!("integer literal `{digits}` is out of range for `Int`"),
                "the largest value an `Int` can hold is 9223372036854775807, and this literal is larger.",
                "use a value between 0 and 9223372036854775807, or build the negative value with arithmetic.",
            )),
        }
    }

    fn string(&mut self, start: Location) -> Result<TokenKind, Diagnostic> {
        self.bump(); // opening quote
        let mut bytes: Vec<u8> = Vec::new();
        // A backslash that starts an escape and is followed by a line feed
        // or the end of the file returns dangling_escape_string directly
        // from the escape branch below, so the scan only needs the ordinary
        // unterminated-string error here (REQ-072).
        loop {
            let Some(ch) = self.peek(0) else {
                return Err(unterminated_string(start));
            };
            if ch == '\n' || (ch == '\r' && self.peek(1) == Some('\n')) {
                return Err(unterminated_string(start));
            }
            if ch == '"' {
                self.bump();
                return Ok(TokenKind::StrLit(bytes));
            }
            if ch == '\\' {
                let escape_start = self.location();
                self.bump();
                let Some(escaped) = self.peek(0) else {
                    return Err(dangling_escape_string(start));
                };
                if escaped == '\n' || (escaped == '\r' && self.peek(1) == Some('\n')) {
                    return Err(dangling_escape_string(start));
                }
                let decoded = match escaped {
                    '\\' => Some(b'\\'),
                    '"' => Some(b'"'),
                    'n' => Some(b'\n'),
                    't' => Some(b'\t'),
                    'r' => Some(b'\r'),
                    '0' => Some(0),
                    _ => None,
                };
                match decoded {
                    Some(byte) => {
                        self.bump();
                        bytes.push(byte);
                    }
                    None => {
                        return Err(Diagnostic::new(
                            codes::E0103,
                            escape_start,
                            format!("invalid escape sequence `\\{}`", escaped.escape_debug()),
                            "the only escapes in a Reef string literal are `\\\\`, `\\\"`, `\\n`, `\\t`, `\\r`, and `\\0`.",
                            "remove the backslash if you meant the character itself, or use one of the supported escapes.",
                        ));
                    }
                }
                continue;
            }
            // Copy the character's UTF-8 encoding.
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            self.bump();
        }
    }
}

fn unterminated_string(start: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E0102,
        start,
        "unterminated string literal",
        "a string literal must end with a closing double quote on the same line it starts on.",
        "add the closing `\"` before the end of the line.",
    )
}

/// E0102 for a string literal whose last character before the line feed or
/// end of the file is a backslash starting an escape. Adding the closing
/// quote as the ordinary help says would make `\"` an escaped quote and
/// leave the string open, so this names the escape first.
fn dangling_escape_string(start: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E0102,
        start,
        "unterminated string literal",
        "a string literal must end with a closing double quote on the same line it starts on.",
        "finish the escape after the backslash, or remove that backslash, then add the closing `\"`.",
    )
}

fn is_ident_start(ch: char) -> bool {
    ch == '_' || ch.is_alphabetic()
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn keyword_or_ident(name: String) -> TokenKind {
    match name.as_str() {
        "fn" => TokenKind::Fn,
        "let" => TokenKind::Let,
        "mut" => TokenKind::Mut,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "while" => TokenKind::While,
        "loop" => TokenKind::Loop,
        "return" => TokenKind::Return,
        "break" => TokenKind::Break,
        "continue" => TokenKind::Continue,
        "print" => TokenKind::Print,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        "Int" => TokenKind::IntType,
        "Bool" => TokenKind::BoolType,
        _ => TokenKind::Ident(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m2_edition_lexes_question_mark_and_m1_rejects_it() {
        let tokens = lex_with_edition("f(x)?", Edition::M2).expect("M2 lexes ?");
        assert!(
            tokens.iter().any(|t| t.kind == TokenKind::Question),
            "{tokens:?}"
        );
        let err = lex("fn main() { f(x)?; }").expect_err("M1 rejects ? with E0101");
        assert_eq!(err.code, codes::E0101);
    }

    fn kinds(source: &str) -> Vec<TokenKind> {
        lex(source)
            .expect("lexing should succeed")
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    fn error(source: &str) -> Diagnostic {
        lex(source).expect_err("lexing should fail")
    }

    #[test]
    fn source_utf8_crlf() {
        // CRLF is one line break; the next line still starts at column 1.
        let tokens = lex("let x = 1;\r\nlet y = 2;\r\n").expect("CRLF source lexes");
        let let_tokens: Vec<_> = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Let)
            .map(|t| t.location)
            .collect();
        assert_eq!(let_tokens, vec![Location::new(1, 1), Location::new(2, 1)]);
        // A multibyte identifier advances the column once per scalar value.
        let tokens = lex("let 温度 = 1;").expect("UTF-8 source lexes");
        assert_eq!(tokens[1].kind, TokenKind::Ident("温度".to_string()));
        assert_eq!(tokens[1].location, Location::new(1, 5));
        assert_eq!(tokens[2].location, Location::new(1, 8));
    }

    #[test]
    fn positions_are_one_based() {
        let tokens = lex("fn main() {\n    let x = 1\n}").expect("lexes");
        let let_token = tokens.iter().find(|t| t.kind == TokenKind::Let).unwrap();
        assert_eq!(let_token.location, Location::new(2, 5));
    }

    #[test]
    fn whitespace_separates_tokens() {
        assert_eq!(
            kinds("1 2\t3\n4\r\n5"),
            vec![
                TokenKind::IntLit(1),
                TokenKind::IntLit(2),
                TokenKind::IntLit(3),
                TokenKind::IntLit(4),
                TokenKind::IntLit(5),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn line_comments() {
        let tokens = kinds("// a comment\nlet x = 1; // trailing\n// end");
        assert_eq!(tokens.first(), Some(&TokenKind::Let));
        assert!(tokens.contains(&TokenKind::Semicolon));
        // `//` inside a string is text.
        assert_eq!(
            kinds("\"a // b\""),
            vec![TokenKind::StrLit(b"a // b".to_vec()), TokenKind::Eof]
        );
    }

    #[test]
    fn identifiers_and_keywords() {
        let tokens = kinds("fn foo_bar _x x1 温度 Int Bool");
        assert_eq!(
            tokens,
            vec![
                TokenKind::Fn,
                TokenKind::Ident("foo_bar".into()),
                TokenKind::Ident("_x".into()),
                TokenKind::Ident("x1".into()),
                TokenKind::Ident("温度".into()),
                TokenKind::IntType,
                TokenKind::BoolType,
                TokenKind::Eof,
            ]
        );
    }

    #[test]
    fn operators_longest_match() {
        let tokens = kinds("-> == != <= >= && || + - * / % < > ! = ( ) { } , ; :");
        assert_eq!(
            tokens,
            vec![
                TokenKind::Arrow,
                TokenKind::EqEq,
                TokenKind::NotEq,
                TokenKind::Le,
                TokenKind::Ge,
                TokenKind::AndAnd,
                TokenKind::OrOr,
                TokenKind::Plus,
                TokenKind::Minus,
                TokenKind::Star,
                TokenKind::Slash,
                TokenKind::Percent,
                TokenKind::Lt,
                TokenKind::Gt,
                TokenKind::Bang,
                TokenKind::Eq,
                TokenKind::LParen,
                TokenKind::RParen,
                TokenKind::LBrace,
                TokenKind::RBrace,
                TokenKind::Comma,
                TokenKind::Semicolon,
                TokenKind::Colon,
                TokenKind::Eof,
            ]
        );
        // `a<=b` is three tokens, not `a < = b` with a stray `=`.
        assert_eq!(
            kinds("a<=b"),
            vec![
                TokenKind::Ident("a".into()),
                TokenKind::Le,
                TokenKind::Ident("b".into()),
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn integer_literal_range() {
        assert_eq!(
            kinds("0 007 9223372036854775807"),
            vec![
                TokenKind::IntLit(0),
                TokenKind::IntLit(7),
                TokenKind::IntLit(i64::MAX),
                TokenKind::Eof
            ]
        );
        let d = error("9223372036854775808");
        assert_eq!(d.code, codes::E0104);
        assert_eq!(d.location, Location::new(1, 1));
        let d = error("x = 12abc");
        assert_eq!(d.code, codes::E0105);
        assert_eq!(d.location, Location::new(1, 5));
        let d = error("0x10");
        assert_eq!(d.code, codes::E0105);
        // an out-of-range digit string with an identifier
        // suffix reports E0105 (the suffix rule is checked first) and its
        // help names an in-range number, because removing the suffix or
        // adding an operator would leave the oversized literal (E0104).
        let d = error("9223372036854775808n");
        assert_eq!(d.code, codes::E0105);
        assert!(d.help.contains("in-range number"), "{}", d.help);
        assert!(d.help.contains("9223372036854775807"), "{}", d.help);
        // An in-range number with a suffix keeps the old help.
        let d = error("12abc");
        assert_eq!(d.code, codes::E0105);
        assert!(!d.help.contains("in-range number"), "{}", d.help);
        assert!(d.help.contains("put an operator"), "{}", d.help);

        // a suffix that cannot start an identifier cannot be
        // separated by an operator, so the help asks to remove it instead.
        let d = error("12\u{662}");
        assert_eq!(d.code, codes::E0105);
        assert_eq!(d.location, Location::new(1, 1));
        assert_eq!(d.message, "invalid integer literal `12\u{662}`");
        assert!(!d.help.contains("put an operator"), "{}", d.help);
        assert!(
            d.help.contains("remove the following characters"),
            "{}",
            d.help
        );
        // `fn` cannot start a name either: `1 + fn` does not parse.
        let d = error("1fn");
        assert_eq!(d.code, codes::E0105);
        assert!(!d.help.contains("put an operator"), "{}", d.help);
        assert!(
            d.help.contains("remove the following characters"),
            "{}",
            d.help
        );
        // An oversized number with the same suffix names the range first.
        let d = error("9223372036854775808\u{662}");
        assert_eq!(d.code, codes::E0105);
        assert!(d.help.contains("in-range decimal number"), "{}", d.help);
        assert!(!d.help.contains("put an operator"), "{}", d.help);
        // A name that starts with an alphabetic character and continues with
        // a Unicode digit is a valid identifier (REQ-005).
        assert_eq!(
            kinds("x\u{662}"),
            vec![TokenKind::Ident("x\u{662}".to_string()), TokenKind::Eof]
        );
        // A real name suffix keeps the operator advice.
        let d = error("1abc");
        assert_eq!(d.code, codes::E0105);
        assert!(d.help.contains("put an operator"), "{}", d.help);
    }

    #[test]
    fn string_literals_and_escapes() {
        assert_eq!(
            kinds("\"a\\n\\t\\r\\\\\\\"\\0b\""),
            vec![
                TokenKind::StrLit(b"a\n\t\r\\\"\0b".to_vec()),
                TokenKind::Eof
            ]
        );
        let d = error("\"line\n\"");
        assert_eq!(d.code, codes::E0102);
        assert_eq!(d.location, Location::new(1, 1));
        let d = error("\"a\\qb\"");
        assert_eq!(d.code, codes::E0103);
        assert_eq!(d.location, Location::new(1, 3));
        let d = error("let x = \"never closed");
        assert_eq!(d.code, codes::E0102);
        assert_eq!(d.location, Location::new(1, 9));
        // REQ-008: a backslash before a line feed leaves the string unterminated.
        let d = error("\"a\\\nb\"");
        assert_eq!(d.code, codes::E0102);
        assert_eq!(d.location, Location::new(1, 1));
        // The ordinary help says to add a closing quote; after a dangling
        // backslash that would escape it and leave the string open again,
        // so the help says to finish the escape or drop the backslash first
        // (REQ-072). This holds before a line feed, a CRLF line break, and
        // the end of the file.
        for (source, expected_help) in [
            ("\"a\\", "finish the escape"),
            ("\"a\\\r\nb\"", "finish the escape"),
            ("\"a\\\nb\"", "finish the escape"),
        ] {
            let d = error(source);
            assert_eq!(d.code, codes::E0102, "{source:?}");
            assert!(
                d.help.contains(expected_help),
                "help for {source:?}: {}",
                d.help
            );
            assert!(
                !d.help.contains("before the end of the line"),
                "the ordinary help was given after a dangling escape: {}",
                d.help
            );
        }
        // Without a dangling backslash the ordinary help stays.
        let d = error("\"oops");
        assert!(d.help.contains("add the closing"), "{}", d.help);
    }

    // M2 step 05: `.` is a token only under the M2 edition, for record field
    // access. The M1 edition keeps reporting it as an unexpected character
    // (E0101) with the same location and message.
    #[test]
    fn m2_edition_lexes_dot_and_m1_rejects_it() {
        let d = error("fn main() { let p = 1; p.x }");
        assert_eq!(d.code, codes::E0101);
        assert_eq!(d.location, Location::new(1, 25));
        assert_eq!(d.message, "unexpected character `.`");

        let tokens = lex_with_edition("p.x", Edition::M2).expect("M2 lexes the dot");
        let kinds: Vec<TokenKind> = tokens.into_iter().map(|token| token.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TokenKind::Ident("p".into()),
                TokenKind::Dot,
                TokenKind::Ident("x".into()),
                TokenKind::Eof,
            ]
        );
        assert_eq!(describe(&TokenKind::Dot), "`.`");
        // Every other token and error is the same in both editions.
        assert_eq!(
            lex_with_edition("fn f() { let x = 1; }", Edition::M2)
                .expect("M2 lexes ordinary source")
                .len(),
            lex("fn f() { let x = 1; }")
                .expect("M1 lexes ordinary source")
                .len()
        );
    }

    #[test]
    fn unexpected_characters_are_rejected() {
        let d = error("let x = 1 @ 2;");
        assert_eq!(d.code, codes::E0101);
        assert_eq!(d.location, Location::new(1, 11));
        assert_eq!(error("let x = 1 & 2;").code, codes::E0101);
        assert_eq!(error("let x = 1 | 2;").code, codes::E0101);
    }

    // the one-based line and column counters are 64-bit and
    // saturate, so a source longer than u32 would not wrap or panic. The
    // counters are started at the largest value and one more character is
    // advanced, without allocating a huge source.
    #[test]
    fn position_counters_saturate_instead_of_wrapping() {
        // A column at u64::MAX stays at u64::MAX after one more character.
        let mut lexer = Lexer {
            chars: vec!['1'],
            index: 0,
            byte: 0,
            line: 1,
            column: u64::MAX,
        };
        assert_eq!(lexer.bump(), Some('1'));
        assert_eq!(lexer.location(), Location::new(1, u64::MAX));
        assert_ne!(lexer.location().column, 0, "the column wrapped to zero");

        // A line at u64::MAX stays there after a line feed, and the column
        // resets to 1.
        let mut lexer = Lexer {
            chars: vec!['\n'],
            index: 0,
            byte: 0,
            line: u64::MAX,
            column: 7,
        };
        assert_eq!(lexer.bump(), Some('\n'));
        assert_eq!(lexer.location(), Location::new(u64::MAX, 1));

        // The old u32 boundary: 4,294,967,295 spaces then `@` puts `@` at
        // column 4,294,967,296, which a u32 could not hold. Simulated by
        // starting the counter just below the boundary: the first `bump`
        // takes it to 2^32 and the next character is at that column.
        let mut lexer = Lexer {
            chars: vec![' ', ' '],
            index: 0,
            byte: 0,
            line: 1,
            column: (u32::MAX - 1) as u64,
        };
        lexer.bump();
        lexer.bump();
        assert_eq!(
            lexer.location(),
            Location::new(1, u32::MAX as u64 + 1),
            "the position past 2^32 must stay one-based"
        );
        // `Location` is 64-bit: the column accepted from `new` matches.
        assert_eq!(Location::new(1, u32::MAX as u64 + 1).column, 4_294_967_296);
    }

    // The token list `lex_with_trivia` returns is identical to `lex`, and the
    // tokens and trivia together cover the source byte for byte in source
    // order: a maximal whitespace run is one item, a `//` comment stops before
    // the line feed that ends it, and every byte belongs to exactly one span.
    #[test]
    fn lex_with_trivia_covers_the_source_without_gaps() {
        for source in [
            "fn main() {\n    let x = 1; // note\n}\n",
            "// lead\r\nlet x = 1;\r\n",
            "  \t let x = 1;   ",
            "let x = 1; // end",
            "\"a // b\" // real",
            "",
            "   ",
            "// only a comment",
        ] {
            let lexed = lex_with_trivia(source).expect("source lexes");
            assert_eq!(lexed.tokens, lex(source).expect("lex agrees"), "{source:?}");
            let mut pieces: Vec<(usize, usize, &str)> = Vec::new();
            for token in &lexed.tokens {
                pieces.push((token.span.start, token.span.end, "token"));
            }
            for item in &lexed.trivia {
                pieces.push((item.span.start, item.span.end, "trivia"));
            }
            pieces.sort_by_key(|(start, _, _)| *start);
            let mut offset = 0usize;
            for (start, end, what) in &pieces {
                assert_eq!(*start, offset, "{source:?}: {what} at {start} leaves a gap");
                offset = *end;
            }
            assert_eq!(offset, source.len(), "{source:?} ends at {offset}");
            // The end-of-file token is zero-width and shares its offset with
            // the end of the last trivia item, so it adds no bytes.
            let eof = lexed.tokens.last().expect("an end-of-file token");
            assert!(eof.span.is_empty());
            assert_eq!(eof.span.start, source.len());
        }
    }

    // Trivia kinds and spans: whitespace runs are merged, a comment runs up
    // to but not including the line feed, and a `//` inside a string literal
    // stays part of the string token instead of becoming a comment.
    #[test]
    fn trivia_kinds_and_spans() {
        let source = "let x = \"a // b\"; // real\n// last";
        let lexed = lex_with_trivia(source).expect("source lexes");
        let texts: Vec<(TriviaKind, &str)> = lexed
            .trivia
            .iter()
            .map(|item| (item.kind, &source[item.span.start..item.span.end]))
            .collect();
        assert_eq!(
            texts,
            vec![
                (TriviaKind::Whitespace, " "),
                (TriviaKind::Whitespace, " "),
                (TriviaKind::Whitespace, " "),
                (TriviaKind::Whitespace, " "),
                (TriviaKind::LineComment, "// real"),
                (TriviaKind::Whitespace, "\n"),
                (TriviaKind::LineComment, "// last"),
            ]
        );
        // A comment at the end of the file ends at the end of the source.
        let last = lexed.trivia.last().expect("trailing comment");
        assert_eq!(last.span.end, source.len());
        // CRLF whitespace is one run and keeps both bytes in its span.
        let crlf = lex_with_trivia("let x = 1;\r\n").expect("CRLF lexes");
        let last_crlf = crlf.trivia.last().expect("trailing line break");
        assert_eq!(last_crlf.kind, TriviaKind::Whitespace);
        assert_eq!(last_crlf.span.len(), 2);
        // A trivia-free source has tokens only.
        let bare = lex_with_trivia("x=1;").expect("bare source lexes");
        assert!(bare.trivia.is_empty());
    }

    // M2 step 06: `::` and `=>` are tokens only under M2; M1 keeps two `:`
    // tokens and `=` followed by `>`.
    #[test]
    fn m2_edition_lexes_double_colon_and_fat_arrow() {
        let tokens = lex_with_edition("A::B(x) => y", Edition::M2).expect("M2 lexes paths");
        let kinds: Vec<TokenKind> = tokens.into_iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            vec![
                TokenKind::Ident("A".into()),
                TokenKind::DoubleColon,
                TokenKind::Ident("B".into()),
                TokenKind::LParen,
                TokenKind::Ident("x".into()),
                TokenKind::RParen,
                TokenKind::FatArrow,
                TokenKind::Ident("y".into()),
                TokenKind::Eof,
            ]
        );
        assert_eq!(describe(&TokenKind::DoubleColon), "`::`");
        assert_eq!(describe(&TokenKind::FatArrow), "`=>`");
        let m1: Vec<TokenKind> = lex("a::b")
            .expect("M1 lexes colons")
            .into_iter()
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            m1,
            vec![
                TokenKind::Ident("a".into()),
                TokenKind::Colon,
                TokenKind::Colon,
                TokenKind::Ident("b".into()),
                TokenKind::Eof,
            ]
        );
    }
}
