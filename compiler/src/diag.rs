//! Compiler diagnostics and their text and JSON renderings.
//!
//! A build reports at most one diagnostic: the first error found. Every
//! diagnostic has a stable code, a one-based source location, a short message,
//! a one-sentence reason, and one sentence suggesting a fix. The text and JSON
//! formats carry the same fields; see `docs/spec/diagnostics.md`.

use std::fmt::Write as _;

/// Declares the stable diagnostic codes and the enumerable [`codes::ALL`]
/// registry from one table, so a code cannot be added to the constants without
/// joining the list the tests enumerate.
macro_rules! diagnostic_codes {
    ($( $(#[$doc:meta])* $name:ident, )+) => {
        /// Stable diagnostic codes. The string values are part of the public
        /// interface of the compiler; do not renumber or reuse them.
        pub mod codes {
            $(
                $(#[$doc])*
                pub const $name: &str = stringify!($name);
            )+

            /// Every registered code, in the order declared.
            pub const ALL: &[&str] = &[$($name),+];
        }
    };
}

diagnostic_codes! {
    /// Unexpected character outside a string or comment.
    E0101,
    /// Unterminated string literal.
    E0102,
    /// Invalid escape sequence in a string literal.
    E0103,
    /// Integer literal above `9223372036854775807`.
    E0104,
    /// Invalid integer literal (identifier character directly after digits).
    E0105,
    /// Unexpected token or end of file where a specific token or construct was
    /// expected.
    E0201,
    /// An expression that is not a call is used as a statement.
    E0202,
    /// A `fn` definition appears inside a block.
    E0203,
    /// An expression or block is nested too deeply for the compiler to parse.
    E0204,
    /// A function declares more parameters than the implementation limit.
    E0205,
    /// A comparison operator is the direct operand of another comparison
    /// operator without grouping (M2 edition).
    E0206,
    /// Use of a variable name with no visible binding.
    E1001,
    /// Call of a name that is neither a declared function nor a visible
    /// variable.
    E1002,
    /// Duplicate function name.
    E1003,
    /// Duplicate parameter name in one function.
    E1004,
    /// The program has no `main` function.
    E1005,
    /// `main` declares parameters or a return type.
    E1006,
    /// A variable is called as if it were a function.
    E1007,
    /// A function name is used as a value or assignment target.
    E1008,
    /// A `let` declares a name already bound in the same block or shadows a
    /// parameter (M2 edition).
    E1009,
    /// An aggregate declaration reuses a name already declared by another
    /// record, variant or function (M2 edition).
    E1010,
    /// A written type name is not a declared record type (M2 edition).
    E1011,
    /// A record declaration names the same field twice (M2 edition).
    E1012,
    /// A record layout contains itself through its record fields (M2
    /// edition).
    E1013,
    /// An aggregate declaration or layout exceeds an implementation limit
    /// (M2 edition).
    E1014,
    /// Type mismatch where a value of a specific type is expected.
    E1101,
    /// `if` or `while` condition is not `Bool`.
    E1102,
    /// Call passes a different number of arguments than the declaration has
    /// parameters.
    E1103,
    /// Operator is applied to operands of the wrong type.
    E1104,
    /// An expression that produces no value (unit) is used where a value is
    /// required.
    E1105,
    /// Assignment to an immutable binding or to a parameter.
    E1106,
    /// A value is missing: bare `return;` in a non-unit function, or a non-unit
    /// body with no tail that can complete normally.
    E1107,
    /// An argument of `print` is neither a string literal, an `Int`, nor a
    /// `Bool`.
    E1108,
    /// A string literal appears anywhere other than directly as a `print`
    /// argument.
    E1109,
    /// `break` or `continue` outside any loop.
    E1110,
    /// `print` is used where a value is required.
    E1111,
    /// A non-unit value is discarded implicitly in a statement position (M2
    /// edition).
    E1112,
    /// An `if` used as a value is missing an `else` branch (M2 edition).
    E1113,
    /// An `if` branch produces a different type from the other value-producing
    /// branches (M2 edition).
    E1114,
    /// A record constructor omits one or more declared fields (M2 edition).
    E1115,
    /// A record constructor writes a declared field out of declaration order
    /// (M2 edition).
    E1116,
    /// A constructor or field projection names a field the record does not
    /// declare (M2 edition).
    E1117,
    /// A record constructor gives the same field more than once (M2 edition).
    E1118,
    /// A field projection is applied to a value that is not a record (M2
    /// edition).
    E1119,
    /// A record constructor takes positional arguments, or a function call
    /// takes named fields (M2 edition).
    E1120,
    /// A record type name is used as a value or assignment target (M2
    /// edition).
    E1121,
    /// A variant declaration names the same case twice (M2 edition).
    E1015,
    /// A record or variant declaration uses the reserved built-in type name
    /// `Option` or `Result` (M2 edition).
    E1016,
    /// A case constructor's payload shape is wrong: a payload-free case
    /// with parentheses, or a payload case with no payload (M2 edition).
    E1017,
    /// A closed variant type name or unbound case constructor is used as a
    /// value or assignment target (M2 edition).
    E1018,
    /// A case path names a case the variant does not declare (M2 edition).
    E1019,
    /// A layout contains itself through records, variants or `Option` types
    /// (M2 edition).
    E1020,
    /// The element type `T` of an `Option<T>` constructor such as
    /// `Option::None` cannot be inferred without an expected type or
    /// annotation (M2 edition).
    E1021,
    /// A pattern does not match the type of the value being matched (M2
    /// edition).
    E1122,
    /// Two match arms cover the same case or the same integer value (M2
    /// edition).
    E1123,
    /// A `match` on a closed variant or `Bool` is missing cases, or an `Int`
    /// match is missing its final `_` arm (M2 edition).
    E1124,
    /// A wildcard `_` arm is used on a closed variant or `Bool` scrutinee
    /// (M2 edition).
    E1125,
    /// An arm appears after a pattern that already covers every remaining
    /// value, such as `_` on `Int` (M2 edition).
    E1126,
    /// A case pattern's payload shape differs from its case (payload
    /// omitted, surplus parentheses, or `_` as binding) (M2 edition).
    E1127,
    /// A `match` scrutinee has a type that cannot be matched (unit), or a
    /// case path's qualifier is not a variant type name (M2 edition).
    E1128,
    /// A branch of a `match` used as a value produces a different type from
    /// the other value-producing branches (M2 edition).
    E1129,
    /// A `Result` value is stored in a binding, field, payload or parameter
    /// instead of being consumed by `match`, `?` or an identical return
    /// (M2 edition).
    E1130,
    /// A `Result` value is discarded implicitly, with `discard`, into
    /// `print` or into a non-`Result` return (M2 edition).
    E1131,
    /// Postfix `?` is applied to an expression that is not a `Result<T, E>`
    /// (including `Option<T>`) (M2 edition).
    E1132,
    /// Postfix `?` is used in `main` or in a function that does not return
    /// `Result` (M2 edition).
    E1133,
    /// Postfix `?` propagates an error domain that differs from the enclosing
    /// function's `Result` error type (M2 edition).
    E1134,
    /// A `Result::Ok` or `Result::Err` constructor cannot infer its
    /// `Result<T, E>` type from an expected return or tail type (M2 edition).
    E1135,
    /// `Result` type argument is invalid: `T` is unit or `Result`,
    /// or `E` is not a user-declared closed variant (M2 edition).
    E1136,
    /// A type parameter substitution or generic body operation violates the
    /// `Copy` bound (M2 edition).
    E1137,
    /// A generic call cannot uniquely infer its type parameter from its
    /// arguments (M2 edition).
    E1138,
    /// A generic call's arguments disagree on the concrete type substitution
    /// or parameter shape for a type parameter (M2 edition).
    E1139,
    /// Generic monomorphization exceeds `MAX_GENERIC_INSTANCES` (1024)
    /// distinct instances in one program (M2 edition).
    E1140,
}

/// A one-based source location. Line and column count Unicode scalar values.
///
/// Both fields are 64-bit so a source of any length the address space can
/// hold keeps a one-based position: a `u32` counter would wrap or panic
/// past 4,294,967,295 characters on one line or one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Location {
    /// One-based line number.
    pub line: u64,
    /// One-based column number, counted in Unicode scalar values.
    pub column: u64,
}

impl Location {
    /// Creates a location at line 1, column 1.
    pub const fn start() -> Self {
        Location { line: 1, column: 1 }
    }

    /// Creates a location from one-based line and column numbers.
    pub const fn new(line: u64, column: u64) -> Self {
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

/// How safely a recorded repair action can be applied without review.
///
/// A type-checking pass only proves the edit satisfies the type rules; it
/// does not prove the edit keeps the author's intent. An edit that only adds
/// missing closing text cannot remove behaviour, while an edit that replaces
/// an expression may drop a call's side effects (a print, a trap or a
/// mutation), so it is offered for review rather than applied
/// automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal while M1 is frozen: only tests read the classification until an
// applier or a public diagnostics interface exists.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Applicability {
    /// The edit only appends missing text; applying it cannot remove code.
    MachineApplicable,
    /// The edit replaces source text and may change behaviour; it must be
    /// reviewed before it is applied.
    RequiresReview,
}

/// A mechanical edit a diagnostic offers on its source.
///
/// Actions stay internal to the compiler while M1 is frozen: they are not
/// rendered in the text or JSON forms. The help sentence and the action are
/// built from the same completion data so they cannot disagree. Each action
/// carries its [`Applicability`]: only an action that merely adds text is
/// `MachineApplicable`; an action that replaces an expression is
/// `RequiresReview`, because the compiler cannot prove the replaced
/// expression had no side effect.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum RepairAction {
    /// Append text at the end of the source file.
    ///
    /// A file may end inside a `//` comment
    /// (`fn zero() {} fn main() { zero( // note`), and text written on that
    /// line would become part of the comment instead of completing the
    /// program. An applier therefore writes a line break first when the file
    /// ends inside a comment, as `RepairAction::apply()` does. Reef has no
    /// block comments, and a line break can only separate tokens or end a
    /// comment, so the extra line never changes what the text means.
    Append { text: String },
    /// Replace the half-open byte range `[start, end)` with `text`.
    ///
    /// Both offsets are UTF-8 character boundaries in the source the
    /// diagnostic was raised on; the range is the span of one expression, so
    /// replacing it substitutes that expression without touching its
    /// neighbours.
    Replace {
        /// Byte offset of the first byte of the range.
        start: usize,
        /// Byte offset one past the last byte of the range.
        end: usize,
        /// The text written in place of the range.
        text: String,
    },
}

impl RepairAction {
    /// How safely this action can be applied without review.
    ///
    /// An `Append` only adds missing closing text, so it is
    /// `MachineApplicable`. A `Replace` rewrites an expression and may
    /// drop a call's side effects (printing, trapping, changing a binding),
    /// so it is `RequiresReview` even though the type checker proved the
    /// replacement type-correct.
    // Internal while M1 is frozen, like `RepairAction` above.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn applicability(&self) -> Applicability {
        match self {
            RepairAction::Append { .. } => Applicability::MachineApplicable,
            RepairAction::Replace { .. } => Applicability::RequiresReview,
        }
    }
}

impl RepairAction {
    /// Applies this action to `source` and returns the repaired text.
    ///
    /// An append keeps `source` as a prefix. When the file ends inside a
    /// `//` comment the appended characters go on a new line, because
    /// written on the commented line they would become part of the comment
    /// instead of completing the program.
    #[cfg(test)]
    pub(crate) fn apply(&self, source: &str) -> String {
        match self {
            RepairAction::Append { text } => {
                if ends_in_line_comment(source) {
                    format!("{source}\n{text}")
                } else {
                    format!("{source}{text}")
                }
            }
            RepairAction::Replace { start, end, text } => {
                assert!(
                    start <= end && *end <= source.len(),
                    "range is within the source"
                );
                assert!(
                    source.is_char_boundary(*start) && source.is_char_boundary(*end),
                    "range is on UTF-8 character boundaries"
                );
                format!("{}{text}{}", &source[..*start], &source[*end..])
            }
        }
    }
}

/// Whether `source` ends inside a `//` comment: a scan that skips string
/// literals and their escapes, so `"a // b"` is text and not a comment.
#[cfg(test)]
fn ends_in_line_comment(source: &str) -> bool {
    let mut chars = source.chars().peekable();
    let mut in_string = false;
    while let Some(ch) = chars.next() {
        if in_string {
            match ch {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '/' if chars.peek() == Some(&'/') => {
                // The comment runs to the first line feed; only a comment
                // that reaches the end of the text counts.
                let mut in_comment = true;
                for next in chars.by_ref() {
                    if next == '\n' {
                        in_comment = false;
                        break;
                    }
                }
                if in_comment {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// One diagnostic's repair actions, boxed so `Diagnostic` stays small enough
/// for a `Result` error variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Repairs(Vec<RepairAction>);

/// How one help clause follows the text before it when composing one
/// suggestion sentence. Every connective lives here so callers never hand
/// trim a period and re-format `, and ` or `, then ` themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelpJoin {
    /// `, <clause>`: the clause already carries its own leading connective
    /// (such as `and ...`) or is a list continuation.
    Comma,
    /// `, and <clause>`: an additional coordinated edit.
    And,
    /// `, then <clause>`: a step performed after the preceding edit.
    Then,
}

/// The comparable body of a clause fragment: surrounding whitespace and any
/// trailing period are dropped so the joiner controls spacing and the single
/// final period. Empty or whitespace-only (or bare `.`) clauses yield `""`.
fn clause_body(clause: &str) -> &str {
    clause.trim().trim_end_matches('.').trim_end()
}

/// Joins `base` and `clause` into one help sentence with `join`, ending in
/// exactly one period. A fragment used as `base` is trimmed of trailing dots
/// before joining so `base` never grows `..`; an empty `clause` appends no
/// connective at all (`"do x."`, never `"do x, then ."`).
pub(crate) fn join_help(base: &str, join: HelpJoin, clause: &str) -> String {
    let base = clause_body(base);
    let clause = clause_body(clause);
    if clause.is_empty() {
        return format!("{base}.");
    }
    match join {
        HelpJoin::Comma => format!("{base}, {clause}."),
        HelpJoin::And => format!("{base}, and {clause}."),
        HelpJoin::Then => format!("{base}, then {clause}."),
    }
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
    /// Internal fact for later help composition: the diagnostic was raised
    /// by using the name of a function that returns no value. Kept out of
    /// the rendered text and JSON forms so later steps can decide from the
    /// semantic fact instead of reading the sentence.
    pub(crate) unit_function: bool,
    /// Internal fact for later help composition: the diagnostic's help
    /// already names replacing the other operand (or both operands) of an
    /// enclosing operator. Kept out of the rendered text and JSON forms so
    /// a later step can skip its own sibling clause from this fact instead
    /// of reading the sentence.
    pub(crate) sibling_operand: bool,
    /// Mechanical edits the help sentence describes, kept out of the
    /// rendered text and JSON forms; internal to the crate while M1 is
    /// frozen.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) repairs: Option<Box<Repairs>>,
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
            unit_function: false,
            sibling_operand: false,
            repairs: None,
        }
    }

    /// Appends one more clause to the help sentence, joined with `, and `
    /// (or `, then ` through `append_then_help`), replacing the sentence's
    /// final period so the result still ends with one. Callers that add the
    /// enclosing position's edit use this instead of trimming the period and
    /// re-formatting the sentence themselves.
    pub(crate) fn append_help(mut self, clause: &str) -> Self {
        self.push_help(clause);
        self
    }

    /// In-place form of `append_help` for a diagnostic borrowed mutably.
    ///
    /// A further step appended to the help means the edit the sentence
    /// already named is not the whole repair: once the sentence names another
    /// edit, the actions recorded so far would leave the program rejected if
    /// applied on their own. They are therefore dropped, so a diagnostic
    /// either carries the complete mechanical repair or stays prose-only;
    /// this keeps the actions and the final sentence from disagreeing. A
    /// caller that wants actions for a composed edit adds the complete set
    /// after composing the sentence.
    pub(crate) fn push_help(&mut self, clause: &str) {
        self.push_joined(HelpJoin::And, clause);
    }

    fn push_joined(&mut self, join: HelpJoin, clause: &str) {
        let adds_step = !clause_body(clause).is_empty();
        self.help = join_help(&self.help, join, clause);
        if adds_step {
            self.repairs = None;
        }
    }

    /// Appends a clause to the help sentence joined with `, then `, replacing
    /// the final period so the result still ends with one. Like `push_help`,
    /// a nonempty clause drops the actions recorded so far because the
    /// sentence now names a further edit the actions do not cover. An empty
    /// or whitespace-only clause leaves the diagnostic unchanged.
    pub(crate) fn append_then_help(mut self, clause: &str) -> Self {
        self.push_then_help(clause);
        self
    }

    /// In-place form of `append_then_help` for a diagnostic borrowed mutably.
    pub(crate) fn push_then_help(&mut self, clause: &str) {
        self.push_joined(HelpJoin::Then, clause);
    }

    /// Appends `instead` before the help sentence's final period (for
    /// builders that defer the trailing word until outer steps are known),
    /// keeping one final period and dropping partial repair actions.
    pub(crate) fn push_instead(&mut self) {
        let base = clause_body(&self.help);
        if base.ends_with(" instead") {
            return;
        }
        self.help = format!("{base} instead.");
        self.repairs = None;
    }

    /// Records a mechanical repair action the help sentence describes.
    /// Drops any structured repair actions recorded on this diagnostic,
    /// keeping its text and help unchanged. Used where a later sibling or
    /// join constraint means one recorded edit would not be complete.
    pub(crate) fn without_repairs(mut self) -> Self {
        self.repairs = None;
        self
    }

    pub(crate) fn with_repair(mut self, action: RepairAction) -> Self {
        self.repairs
            .get_or_insert_with(|| Box::new(Repairs(Vec::new())))
            .0
            .push(action);
        self
    }

    /// The mechanical repair actions this diagnostic offers; empty for
    /// prose-only help. Internal to the crate while M1 is frozen.
    #[cfg(test)]
    pub(crate) fn repairs(&self) -> &[RepairAction] {
        self.repairs
            .as_deref()
            .map(|repairs| repairs.0.as_slice())
            .unwrap_or(&[])
    }

    /// Records whether the diagnostic was raised by using a function name
    /// that returns no value, so a later help step can append its clause
    /// from this fact rather than reading the help sentence.
    pub(crate) fn with_unit_function(mut self, returns_unit: bool) -> Self {
        if returns_unit {
            self.unit_function = true;
        }
        self
    }

    /// Records whether the diagnostic's help already names replacing the
    /// other operand (or both operands) of an enclosing operator, so a
    /// later help step can skip its own sibling clause from this fact
    /// rather than reading the help sentence.
    pub(crate) fn with_sibling_operand(mut self, names_sibling: bool) -> Self {
        if names_sibling {
            self.sibling_operand = true;
        }
        self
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
    fn help_append_keeps_one_final_period() {
        let plain = Diagnostic::new(
            codes::E1101,
            Location::new(1, 1),
            "type mismatch",
            "a value has the wrong type.",
            "change the expression.",
        );
        assert_eq!(
            plain.clone().append_help("add a tail value").help,
            "change the expression, and add a tail value."
        );
        assert_eq!(
            plain.clone().append_then_help("pass a value").help,
            "change the expression, then pass a value."
        );
        let mut updated = plain.clone();
        updated.push_help("add a tail value");
        assert_eq!(updated.help, "change the expression, and add a tail value.");
    }

    // A further help step means the earlier named edit is not the whole
    // repair, so the actions recorded so far are dropped and the diagnostic
    // stays prose-only; an empty clause or a single sentence keeps them.
    #[test]
    fn help_appended_clause_drops_incomplete_repair_actions() {
        let plain = Diagnostic::new(
            codes::E1104,
            Location::new(1, 1),
            "operator `-` cannot be applied to `Bool`",
            "the `-` operator requires an operand of type `Int`.",
            "change the operand to `Int`.",
        );
        let replace = RepairAction::Replace {
            start: 0,
            end: 4,
            text: "0".to_string(),
        };
        let single = plain.clone().with_repair(replace.clone());
        assert_eq!(single.repairs(), std::slice::from_ref(&replace));
        // An empty appended clause adds no edit and keeps the action.
        let mut empty = single.clone();
        empty.push_help("");
        assert_eq!(empty, single);
        // A nonempty clause names another edit: the recorded action would
        // leave the program rejected on its own, so it is dropped.
        let mut widened = single.clone();
        widened.push_help("replace the other operand with a `Bool` expression");
        assert!(
            widened.repairs().is_empty(),
            "a further step drops the earlier actions: {:?}",
            widened.repairs()
        );
        assert_eq!(
            widened.help,
            "change the operand to `Int`, and replace the other operand with a `Bool` expression."
        );
        let chained = single.clone().append_then_help("call the function first");
        assert!(
            chained.repairs().is_empty(),
            "a `then` step drops the earlier actions too"
        );
        // An empty `then` clause leaves the whole diagnostic unchanged (no `, then .`).
        let kept = single.clone().append_then_help("");
        assert_eq!(kept, single);
        assert_eq!(kept.repairs(), &[replace]);
        // Whitespace-only or bare-period clauses also add nothing and keep repairs.
        for blank in ["   ", ".", " . ", "\t"] {
            assert_eq!(single.clone().append_help(blank), single, "blank {blank:?}");
            assert_eq!(
                single.clone().append_then_help(blank),
                single,
                "blank {blank:?}"
            );
        }
        // Nonempty clauses trim surrounding whitespace and trailing periods so
        // the composed sentence never grows `..` or double spaces.
        assert_eq!(
            plain.clone().append_help("  pass a value.  ").help,
            "change the operand to `Int`, and pass a value."
        );
        assert_eq!(
            plain.clone().append_then_help(" call it first. ").help,
            "change the operand to `Int`, then call it first."
        );
        assert_eq!(
            plain.clone().append_then_help("").help,
            "change the operand to `Int`."
        );
    }

    #[test]
    fn help_join_connectives_and_instead_keep_one_clean_sentence() {
        assert_eq!(
            join_help("do a.", HelpJoin::Comma, "and do b"),
            "do a, and do b."
        );
        assert_eq!(join_help("do a.", HelpJoin::Comma, ""), "do a.");
        assert_eq!(join_help("do a", HelpJoin::And, "do b."), "do a, and do b.");
        assert_eq!(
            join_help("do a", HelpJoin::Then, "do b"),
            "do a, then do b."
        );
        assert_eq!(join_help("do a", HelpJoin::Then, "  "), "do a.");

        let mut d = Diagnostic::new(
            codes::E1104,
            Location::new(1, 1),
            "m",
            "r.",
            "compare the two values",
        );
        d.push_instead();
        assert_eq!(d.help, "compare the two values instead.");
        d.push_instead();
        assert_eq!(d.help, "compare the two values instead.");
    }

    // A repair that only appends missing text is safe to apply without
    // review; a repair that replaces source text may drop a call's side
    // effects, so it is marked for review.
    #[test]
    fn repair_applicability_distinguishes_append_from_replace() {
        let append = RepairAction::Append {
            text: ")".to_string(),
        };
        let replace = RepairAction::Replace {
            start: 0,
            end: 4,
            text: "0".to_string(),
        };
        assert_eq!(append.applicability(), Applicability::MachineApplicable);
        assert_eq!(replace.applicability(), Applicability::RequiresReview);
        // The recorded actions of a diagnostic carry the same classification:
        // a single closing append stays machine-applicable.
        let plain = Diagnostic::new(
            codes::E0201,
            Location::new(1, 1),
            "expected `)`",
            "the grammar of Reef does not allow this token here.",
            "add `)` to close the argument list.",
        )
        .with_repair(append.clone());
        assert!(
            plain
                .repairs()
                .iter()
                .all(|action| { action.applicability() == Applicability::MachineApplicable })
        );
        let replaced = plain.with_repair(replace.clone());
        assert!(
            replaced
                .repairs()
                .iter()
                .any(|action| action.applicability() == Applicability::RequiresReview),
            "a recorded Replace is marked for review"
        );
    }

    #[test]
    fn repair_actions_stay_out_of_rendered_output() {
        let plain = Diagnostic::new(
            codes::E0201,
            Location::new(1, 1),
            "expected `)`",
            "the grammar of Reef does not allow this token here.",
            "write `)` at the end of the file.",
        );
        let repaired = plain.clone().with_repair(RepairAction::Append {
            text: ")".to_string(),
        });
        assert_eq!(plain.render_text("a.rf"), repaired.render_text("a.rf"));
        assert_eq!(plain.render_json("a.rf"), repaired.render_json("a.rf"));
        assert!(plain.repairs().is_empty());
        assert_eq!(
            repaired.repairs(),
            &[RepairAction::Append {
                text: ")".to_string()
            }]
        );
    }

    #[test]
    fn composition_facts_stay_out_of_rendered_output() {
        let plain = Diagnostic::new(
            codes::E1101,
            Location::new(3, 13),
            "type mismatch: expected `Int`, found `Bool`",
            "a value of type `Bool` is not an `Int`.",
            "use an `Int` expression here.",
        );
        let marked = plain
            .clone()
            .with_unit_function(true)
            .with_sibling_operand(true);
        assert_eq!(plain.render_text("a.rf"), marked.render_text("a.rf"));
        assert_eq!(plain.render_json("a.rf"), marked.render_json("a.rf"));
        assert_eq!(plain.clone().with_unit_function(false), plain);
        assert_eq!(plain.clone().with_sibling_operand(false), plain);
    }

    #[test]
    fn json_escaping() {
        let mut out = String::new();
        push_json_string(&mut out, "a\"b\\c\nd\te\u{1}f\u{00e9}中");
        assert_eq!(out, "\"a\\\"b\\\\c\\nd\\te\\u0001f\u{00e9}中\"");
    }

    // a position past `u32::MAX` and one at `u64::MAX` are
    // rendered with every decimal digit in both the text location and the
    // JSON number; a cast to a narrower type anywhere would truncate them.
    #[test]
    fn high_locations_keep_every_decimal_digit() {
        let past_u32 = Location::new(4_294_967_296, 4_294_967_297);
        let at_max = Location::new(u64::MAX, u64::MAX);
        for (location, line, column) in [
            (past_u32, "4294967296", "4294967297"),
            (at_max, "18446744073709551615", "18446744073709551615"),
        ] {
            let d = Diagnostic::new(
                codes::E1101,
                location,
                "type mismatch: expected `Int`, found `Bool`",
                "a value of type `Bool` is not an `Int`.",
                "use an `Int` expression here.",
            );
            let text = d.render_text("hello.rf");
            let prefix = format!("hello.rf:{line}:{column}: error[E1101]: ");
            assert!(
                text.starts_with(&prefix),
                "text lost part of the position: {text:?}"
            );
            let json = d.render_json("hello.rf");
            let fields = format!("\"line\":{line},\"column\":{column},\"message\":");
            assert!(
                json.contains(&fields),
                "JSON lost part of the position: {json:?}"
            );
        }
    }

    // An append keeps the file as a prefix, and starts a new line only when
    // the file ends inside a `//` comment, where the text would otherwise
    // join the comment. A `//` inside a string literal is text, not a
    // comment; so is one on an earlier line.
    #[test]
    fn append_applies_on_a_new_line_inside_a_comment() {
        let append = |text: &str| RepairAction::Append {
            text: text.to_string(),
        };
        assert_eq!(append("; }").apply("fn main() {"), "fn main() {; }");
        assert_eq!(
            append("); }").apply("fn main() { zero( // note"),
            "fn main() { zero( // note\n); }"
        );
        assert_eq!(
            append("); }").apply("fn main() { zero( // note\n"),
            "fn main() { zero( // note\n); }"
        );
        // A comment that ends before the file does is not a trailing one.
        assert_eq!(
            append("; }").apply("// note\nfn main() {"),
            "// note\nfn main() {; }"
        );
        // `//` inside a string literal does not start a comment.
        assert_eq!(
            append(")").apply("fn main() { print(\"a // b\""),
            "fn main() { print(\"a // b\")"
        );
        // An escaped quote does not end the string literal.
        assert_eq!(
            append(")").apply("fn main() { print(\"a \\\" // b\""),
            "fn main() { print(\"a \\\" // b\")"
        );
    }
}
