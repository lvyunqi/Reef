//! Compiler diagnostics and their text and JSON renderings.
//!
//! A build reports at most one diagnostic: the first error found. Every
//! diagnostic has a stable code, a one-based source location, a short message,
//! a one-sentence reason, and one sentence suggesting a fix. The text and JSON
//! formats carry the same fields; see `docs/spec/diagnostics.md`.

use std::fmt::Write as _;

/// Stable diagnostic codes. The string values are part of the public
/// interface of the compiler; do not renumber or reuse them.
pub mod codes {
    /// Unexpected character outside a string or comment.
    pub const E0101: &str = "E0101";
    /// Unterminated string literal.
    pub const E0102: &str = "E0102";
    /// Invalid escape sequence in a string literal.
    pub const E0103: &str = "E0103";
    /// Integer literal above `9223372036854775807`.
    pub const E0104: &str = "E0104";
    /// Invalid integer literal (identifier character directly after digits).
    pub const E0105: &str = "E0105";
    /// Unexpected token or end of file where a specific token or construct was
    /// expected.
    pub const E0201: &str = "E0201";
    /// An expression that is not a call is used as a statement.
    pub const E0202: &str = "E0202";
    /// A `fn` definition appears inside a block.
    pub const E0203: &str = "E0203";
    /// An expression or block is nested too deeply for the compiler to parse.
    pub const E0204: &str = "E0204";
    /// A function declares more parameters than the implementation limit.
    pub const E0205: &str = "E0205";
    /// Use of a variable name with no visible binding.
    pub const E1001: &str = "E1001";
    /// Call of a name that is neither a declared function nor a visible
    /// variable.
    pub const E1002: &str = "E1002";
    /// Duplicate function name.
    pub const E1003: &str = "E1003";
    /// Duplicate parameter name in one function.
    pub const E1004: &str = "E1004";
    /// The program has no `main` function.
    pub const E1005: &str = "E1005";
    /// `main` declares parameters or a return type.
    pub const E1006: &str = "E1006";
    /// A variable is called as if it were a function.
    pub const E1007: &str = "E1007";
    /// A function name is used as a value or assignment target.
    pub const E1008: &str = "E1008";
    /// Type mismatch where a value of a specific type is expected.
    pub const E1101: &str = "E1101";
    /// `if` or `while` condition is not `Bool`.
    pub const E1102: &str = "E1102";
    /// Call passes a different number of arguments than the declaration has
    /// parameters.
    pub const E1103: &str = "E1103";
    /// Operator is applied to operands of the wrong type.
    pub const E1104: &str = "E1104";
    /// An expression that produces no value (unit) is used where a value is
    /// required.
    pub const E1105: &str = "E1105";
    /// Assignment to an immutable binding or to a parameter.
    pub const E1106: &str = "E1106";
    /// A value is missing: bare `return;` in a non-unit function, or a non-unit
    /// body with no tail that can complete normally.
    pub const E1107: &str = "E1107";
    /// An argument of `print` is neither a string literal, an `Int`, nor a
    /// `Bool`.
    pub const E1108: &str = "E1108";
    /// A string literal appears anywhere other than directly as a `print`
    /// argument.
    pub const E1109: &str = "E1109";
    /// `break` or `continue` outside any loop.
    pub const E1110: &str = "E1110";
    /// `print` is used where a value is required.
    pub const E1111: &str = "E1111";
}

/// A one-based source location. Line and column count Unicode scalar values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Location {
    /// One-based line number.
    pub line: u32,
    /// One-based column number, counted in Unicode scalar values.
    pub column: u32,
}

impl Location {
    /// Creates a location at line 1, column 1.
    pub const fn start() -> Self {
        Location { line: 1, column: 1 }
    }

    /// Creates a location from one-based line and column numbers.
    pub const fn new(line: u32, column: u32) -> Self {
        Location { line, column }
    }
}

/// Escapes user text for a single-line text message.
///
/// A path may contain a line feed, a carriage return, or a backslash. Written
/// raw, a line feed would break a diagnostic's fixed three-line form or turn
/// a one-line driver error into two lines. In text output those three
/// characters are written as the two-character escapes \\, \n, and \r, so the
/// text can be read back unambiguously. JSON output needs no such escape.
pub fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

/// A single error found while compiling a source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable error code, for example `E1101`.
    pub code: &'static str,
    /// One-based source position the diagnostic refers to.
    pub location: Location,
    /// Short statement of what is wrong, without a trailing period.
    pub message: String,
    /// One-sentence explanation of why it is wrong, ending with a period.
    pub reason: String,
    /// One sentence suggesting how to fix it, ending with a period.
    pub help: String,
}

impl Diagnostic {
    /// Creates a diagnostic. Callers are responsible for the wording rules on
    /// `message`, `reason`, and `help`.
    pub fn new(
        code: &'static str,
        location: Location,
        message: impl Into<String>,
        reason: impl Into<String>,
        help: impl Into<String>,
    ) -> Self {
        Diagnostic {
            code,
            location,
            message: message.into(),
            reason: reason.into(),
            help: help.into(),
        }
    }

    /// Renders the diagnostic in the default text format, with a final line
    /// feed after the last line.
    pub fn render_text(&self, file: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{}:{}:{}: error[{}]: {}",
            escape_text(file),
            self.location.line,
            self.location.column,
            self.code,
            self.message
        );
        let _ = writeln!(out, "  = reason: {}", self.reason);
        let _ = writeln!(out, "  = help: {}", self.help);
        out
    }

    /// Renders the diagnostic as the compact JSON form, followed by a line
    /// feed. The field order is fixed: `severity`, `code`, `file`, `line`,
    /// `column`, `message`, `reason`, `help`.
    pub fn render_json(&self, file: &str) -> String {
        let mut out = String::new();
        out.push_str("{\"diagnostics\":[{\"severity\":\"error\",\"code\":");
        push_json_string(&mut out, self.code);
        out.push_str(",\"file\":");
        push_json_string(&mut out, file);
        let _ = write!(
            out,
            ",\"line\":{},\"column\":{},\"message\":",
            self.location.line, self.location.column
        );
        push_json_string(&mut out, &self.message);
        out.push_str(",\"reason\":");
        push_json_string(&mut out, &self.reason);
        out.push_str(",\"help\":");
        push_json_string(&mut out, &self.help);
        out.push_str("}]}\n");
        out
    }
}

/// Appends `text` to `out` as a JSON string literal. Non-ASCII characters are
/// written as UTF-8; only quote, backslash, and control characters are
/// escaped.
fn push_json_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_rendering_has_three_lines() {
        let d = Diagnostic::new(
            codes::E1101,
            Location::new(3, 13),
            "type mismatch: expected `Int`, found `Bool`",
            "a value of type `Bool` is not an `Int`.",
            "use an `Int` expression here.",
        );
        let text = d.render_text("hello.rf");
        assert_eq!(
            text,
            "hello.rf:3:13: error[E1101]: type mismatch: expected `Int`, found `Bool`\n  = reason: a value of type `Bool` is not an `Int`.\n  = help: use an `Int` expression here.\n"
        );
        assert_eq!(text.lines().count(), 3);
    }

    #[test]
    fn json_rendering_is_compact_and_ordered() {
        let d = Diagnostic::new(
            codes::E1101,
            Location::new(3, 13),
            "type mismatch: expected `Int`, found `Bool`",
            "a value of type `Bool` is not an `Int`.",
            "use an `Int` expression here.",
        );
        assert_eq!(
            d.render_json("hello.rf"),
            "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1101\",\"file\":\"hello.rf\",\"line\":3,\"column\":13,\"message\":\"type mismatch: expected `Int`, found `Bool`\",\"reason\":\"a value of type `Bool` is not an `Int`.\",\"help\":\"use an `Int` expression here.\"}]}\n"
        );
    }

    #[test]
    fn json_escaping() {
        let mut out = String::new();
        push_json_string(&mut out, "a\"b\\c\nd\te\u{1}f\u{00e9}中");
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\te\\u0001f\u{00e9}中\"");
    }
}
