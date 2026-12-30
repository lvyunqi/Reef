//! Language profile selection.
//!
//! A build selects one explicit profile for the whole invocation. The M1
//! profile is the frozen slice described by `docs/spec/`; the M2 profile is
//! the edition adopted by [RFC 0008](../../docs/rfcs/0008-m2-library-and-client.md).
//! Profiles share every stage until an M2 rule with its own recorded decision
//! changes one: today the parser accepts one trailing comma in a parameter or
//! argument list under M2 (RFC 0007 REQ-006), requires the semicolon on
//! `return`, `break` and `continue` directly before `}` (REQ-003), and
//! rejects a comparison directly inside another comparison (REQ-004,
//! `E0206`), parses `if` and blocks as expressions in every value position
//! (REQ-001), while the checker rejects a duplicate binding in the same block
//! and a `let` that shadows a parameter (REQ-005, `E1009`), rejects a
//! non-unit value discarded implicitly by an expression statement or a
//! discarded block tail (REQ-002, `E1112`), rejects a value `if` without an
//! `else` branch (REQ-001, `E1113`) and a value `if` branch whose type
//! differs from the other value-producing branches (REQ-001, `E1114`), and
//! accepts the explicit `discard expr;` statement that consumes a non-unit
//! value on purpose (REQ-002, `E1105` for a unit expression, and `discard`
//! is a reserved word there), and treats parentheses as grouping only
//! (REQ-011: a parenthesised call is a statement and a parenthesised string
//! literal is a direct `print` argument). M2 also adds nominal records
//! (RFC 0006 REQ-001, REQ-006, REQ-007, accepted for the M2 edition on
//! 2026-12-30): the lexer emits `.` for field access, the parser accepts
//! `record Name { ... }` declarations (with `record` reserved),
//! `Name(field: value, ...)` constructions and `p.x` projections, and the
//! checker resolves nominal record layouts, checks fields in declaration
//! order and copies scalar-only records by value; every M1 input keeps its
//! M1 diagnostics and output.

/// The language profile a build runs under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// The frozen M1 slice; the default when no `--edition` option is given.
    M1,
    /// The M2 profile selected by `--edition=m2`.
    M2,
}

impl Edition {
    /// The value that names this profile on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Edition::M1 => "m1",
            Edition::M2 => "m2",
        }
    }

    /// Parses an `--edition` option value: `m1` or `m2`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "m1" => Some(Edition::M1),
            "m2" => Some(Edition::M2),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edition_names_and_values_agree() {
        assert_eq!(Edition::parse("m1"), Some(Edition::M1));
        assert_eq!(Edition::parse("m2"), Some(Edition::M2));
        assert_eq!(Edition::parse("m3"), None);
        assert_eq!(Edition::parse("M1"), None);
        assert_eq!(Edition::parse(""), None);
        assert_eq!(Edition::M1.name(), "m1");
        assert_eq!(Edition::M2.name(), "m2");
    }
}
