//! Binary operand edit clauses, statement alternatives and operand help rewriting.
use super::*;

/// The moved-call clause a statement alternative starts with: a singular
/// call, or plural when the operator has two unit operands to move.
fn moved_call(plural: bool) -> &'static str {
    if plural {
        "call the functions as separate statements first"
    } else {
        "call the function as a separate statement first"
    }
}

/// The statement-alternative clause a binary-operand help ends with when
/// the operator has no working operand edit: a call to move to its own
/// statement, singular or plural to match the number of calls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Alternative {
    Singular,
    Plural,
}

impl Alternative {
    /// The clause that follows the sentence body.
    pub(super) fn clause(self) -> &'static str {
        match self {
            Self::Singular => "or call the function as a separate statement",
            Self::Plural => "or call the functions as separate statements",
        }
    }

    /// Whether the alternative moves two or more calls rather than one.
    fn is_plural(self) -> bool {
        self == Self::Plural
    }
}

/// A binary-operand help before or after its statement alternative is
/// rewritten: the sentence body without the statement-alternative clause,
/// whether it names replacing the other operand or both operands of an
/// enclosing comparison, the alternative clause it carries when its first
/// edit is moving a call, and whether the sentence ends with `instead` when
/// no further step is appended. The `instead` word and the alternative
/// clause are rendered from structure rather than matched and rewritten in
/// the sentence text; the body keeps the comma or semicolon that precedes
/// the clause.
pub(super) struct OperandHelp {
    text: String,
    names_sibling: bool,
    alternative: Option<Alternative>,
    ends_instead: bool,
}

impl OperandHelp {
    /// A help whose sentence is complete as given.
    fn plain(text: impl Into<String>, names_sibling: bool) -> Self {
        Self {
            text: text.into(),
            names_sibling,
            alternative: None,
            ends_instead: false,
        }
    }

    /// A help whose sentence ends with `instead`.
    fn instead(text: impl Into<String>, names_sibling: bool) -> Self {
        Self {
            text: text.into(),
            names_sibling,
            alternative: None,
            ends_instead: true,
        }
    }

    /// A help whose sentence body is followed by the statement-alternative
    /// clause; `text` ends with the comma or semicolon before the clause.
    fn alternative(text: impl Into<String>, alternative: Alternative, names_sibling: bool) -> Self {
        Self {
            text: text.into(),
            names_sibling,
            alternative: Some(alternative),
            ends_instead: true,
        }
    }
}

/// The inputs of `rewrite_statement_alternative()`: the surrounding context
/// and the facts the rewrite reads.
pub(super) struct StatementAlternative {
    pub(super) context: Context,
    pub(super) result: HType,
    pub(super) lhs_unit_wrapped: bool,
    pub(super) rhs_unit_wrapped: bool,
    pub(super) operand_type: Option<HType>,
}

/// An `E1104` diagnostic after its statement alternative is rendered for
/// the surrounding position: the help carried on a `Diagnostic` so further
/// outer steps go through `Diagnostic`'s clause composition, and whether
/// `instead` is still deferred.
pub(super) struct RewrittenHelp {
    pub(super) help: Diagnostic,
    /// Whether the rewritten help already names the position's final step.
    pub(super) handled_step: bool,
    /// Whether the sentence ends with `instead` when no further step is
    /// appended; a rewrite or an appended step clears it.
    ends_instead: bool,
}

impl RewrittenHelp {
    /// Appends an enclosing position's `, then` step through `Diagnostic`'s
    /// composition rule: a further step makes the deferred `instead` word
    /// redundant, so it is cleared.
    pub(super) fn push_outer_step(&mut self, step: &str) {
        self.help.push_then_help(step);
        self.ends_instead = false;
    }

    /// Finishes the diagnostic: a help still flagged `instead` gets the word
    /// through `Diagnostic::push_instead`.
    pub(super) fn into_diagnostic(mut self) -> Diagnostic {
        if self.ends_instead {
            self.help.push_instead();
        }
        self.help
    }
}

/// Renders the statement alternative for a binary-operand help in the
/// surrounding position: a help carrying the alternative clause either
/// replaces it with the position's complete edit or keeps it, and every
/// other help is returned unchanged. Returns the help with any clause it
/// keeps already rendered (the trailing `instead` still deferred), whether
/// the position's final step is included, and whether the help names
/// replacing the sibling operand.
pub(super) fn rewrite_statement_alternative(
    alternative: StatementAlternative,
    help: OperandHelp,
    diagnostic_parts: (Location, &str, HType, HType, String),
) -> RewrittenHelp {
    let (location, symbol, lhs, rhs, reason) = diagnostic_parts;
    let StatementAlternative {
        context,
        result,
        lhs_unit_wrapped,
        rhs_unit_wrapped,
        operand_type,
    } = alternative;
    let OperandHelp {
        text,
        names_sibling: base_names_sibling,
        alternative: clause,
        ends_instead,
    } = help;
    let unwrap = if lhs_unit_wrapped || rhs_unit_wrapped {
        "remove the parentheses around the `()` operand, "
    } else {
        ""
    };
    let plural = clause.is_some_and(Alternative::is_plural);
    let (replacement, handled_step, replacement_names_sibling) =
        statement_alternative(context, result, operand_type, unwrap, plural);
    let (help_text, handled_step, names_sibling, ends_instead) = match clause {
        Some(_) if !replacement.is_empty() => (
            format!("{text} {replacement}"),
            handled_step,
            base_names_sibling || replacement_names_sibling,
            false,
        ),
        Some(clause) => (
            format!("{text} {}.", clause.clause()),
            false,
            base_names_sibling,
            ends_instead,
        ),
        None => (text, false, base_names_sibling, ends_instead),
    };
    let help = Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        help_text,
    )
    .with_sibling_operand(names_sibling);
    RewrittenHelp {
        help,
        handled_step,
        ends_instead,
    }
}

/// The statement-alternative sentence for a binary-operand help in
/// `context`: what the moved call leaves to do (`replacement`), whether that
/// sentence already contains the position's final step (`handled_step`), and
/// whether it names replacing a sibling operand (`replacement_names_sibling`).
/// `unwrap` is the shared "remove the parentheses around the `()` operand, "
/// prefix; `plural` selects "call the functions as separate statements
/// first" for an operator with two unit operands. An empty replacement means
/// the context has no alternative to offer.
fn statement_alternative(
    context: Context,
    result: HType,
    operand_type: Option<HType>,
    unwrap: &str,
    plural: bool,
) -> (String, bool, bool) {
    let call = moved_call(plural);
    match context {
        Context::Condition => (
            format!("or {unwrap}{call}, then write a `Bool` condition such as `0 < 1`."),
            true,
            false,
        ),
        Context::Init => (
            format!(
                "or {unwrap}{call}, then initialize the variable with a value of type `{}` such as `{}`.",
                result.name(),
                sample_value(result)
            ),
            true,
            false,
        ),
        Context::ExpectedInit(ty) if ty != HType::Unit => (
            format!(
                "or {unwrap}{call}, then initialize the variable with a value of type `{}` such as `{}`.",
                ty.name(),
                sample_value(ty)
            ),
            true,
            false,
        ),
        Context::ExpectedInit(HType::Unit) => (String::new(), false, false),
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit) => {
            let value = match result {
                HType::Int => "an `Int` expression such as `0 + 1`",
                HType::Bool => "a `Bool` expression such as `0 < 1`",
                HType::Unit => "a value",
                HType::Record(_) | HType::Variant(_) => "a value",
            };
            (
                format!(
                    "or {unwrap}{call}, then print {value} in a statement, because the block's value must be `()`."
                ),
                true,
                false,
            )
        }
        Context::Expected(ty)
        | Context::Tail(ty)
        | Context::Return(ty)
        | Context::Operand(ty)
        | Context::OperandSame(Some(ty), _)
            if ty != HType::Unit =>
        {
            (
                format!(
                    "or {unwrap}{call}, then supply a value of type `{}` here.",
                    ty.name()
                ),
                true,
                false,
            )
        }
        // A comparison whose sibling operand is unit: the moved call leaves a
        // hole of the operator's result type, and the unit sibling must be
        // called as a statement and replaced too, or the comparison stays
        // rejected.
        Context::OperandSame(Some(HType::Unit), peer_wrapped) => {
            let unwrap_peer = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            (
                format!(
                    "or {unwrap}{call}, then supply a value of type `{}` here, and {unwrap_peer}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type.",
                    result.name(),
                    operand_article(result)
                ),
                true,
                true,
            )
        }
        Context::OperandSame(None, _) => (
            format!("or {unwrap}{call}, then compare two values of the same type."),
            true,
            false,
        ),
        // An unconstrained value position (a `print` argument or an untyped
        // operand): the moved call still needs a replacement for the operand.
        Context::Value => value_alternative(operand_type, unwrap, plural),
        _ => (String::new(), false, false),
    }
}

/// The statement alternative for an unconstrained value position (`Value`):
/// with a known non-unit operand type the moved call leaves that type to
/// supply on both sides; otherwise the comparison only needs two values of
/// the same type. `plural` selects the moved-call wording as in
/// `statement_alternative()`.
fn value_alternative(
    operand_type: Option<HType>,
    unwrap: &str,
    plural: bool,
) -> (String, bool, bool) {
    let call = moved_call(plural);
    match operand_type {
        Some(ty) if ty != HType::Unit => (
            format!(
                "or {unwrap}{call}, then use {} as the operand and make both operands `{}`.",
                operand_article(ty),
                ty.name()
            ),
            true,
            true,
        ),
        _ => (
            format!("or {unwrap}{call}, then compare two values of the same type."),
            true,
            false,
        ),
    }
}

/// The type the operator requires of its operands, used to complete the
/// statement alternative: it comes from the operator, never from the
/// sibling, which can have another type. For `==` and
/// `!=` either value type fits, so the non-unit sibling is named when it is
/// a value type and the operand is otherwise unconstrained.
pub(super) fn statement_operand_type(op: BinOp, lhs: HType, rhs: HType) -> Option<HType> {
    match HType::binary_operand_rule(op) {
        crate::hir::OperandRule::Exact(required) => Some(required),
        // `SameComparable` (`Eq`/`Ne`) accepts either scalar value type, so
        // the non-unit sibling names the operand type when one side is unit.
        crate::hir::OperandRule::SameComparable => match (lhs, rhs) {
            (HType::Unit, other) | (other, HType::Unit) if other != HType::Unit => Some(other),
            _ => None,
        },
    }
}

/// Arithmetic operators with mismatched operands: the help names the operand edit.
/// Returns the help, whether it names replacing the other operand or both
/// operands of an enclosing comparison, and whether it carries the
/// statement alternative.
fn arithmetic_operand_help(
    lhs: HType,
    rhs: HType,
    context: Context,
    required: Option<HType>,
) -> OperandHelp {
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let mixed = !unit_operand && lhs != rhs;
    let both_bool = lhs == HType::Bool && rhs == HType::Bool;
    if both_unit {
        OperandHelp::alternative(
            "the operator needs two `Int` operands: replace both `()` operands with `Int` expressions,",
            Alternative::Plural,
            false,
        )
    } else if unit_operand
        && (lhs != HType::Unit && lhs != HType::Int || rhs != HType::Unit && rhs != HType::Int)
    {
        OperandHelp::alternative(
            "the operator needs two `Int` operands: replace the `()` operand with an `Int` expression and the other operand with an `Int` expression,",
            Alternative::Singular,
            true,
        )
    } else if unit_operand {
        if matches!(
            context,
            Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
        ) {
            // Fixing the operand alone still leaves an `Int` where the
            // block must produce `()`.
            OperandHelp::alternative(
                "replace the `()` operand with an `Int` expression and print the result in a statement;",
                Alternative::Singular,
                false,
            )
        } else {
            OperandHelp::alternative(
                "replace the `()` operand with an `Int` expression,",
                Alternative::Singular,
                false,
            )
        }
    } else if mixed {
        OperandHelp::plain(
            "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
            true,
        )
    } else if both_bool {
        // Comparing two Bool values with `==` would produce a Bool,
        // so it is only a valid edit when the position needs no
        // particular type; in an `Int` position only the arithmetic
        // edit keeps the result type.
        if required.is_none() {
            OperandHelp::plain(
                "write `==` or `!=` to compare the two `Bool` values, or replace both operands with `Int` values to do arithmetic.",
                true,
            )
        } else {
            OperandHelp::plain(
                "replace both operands with `Int` values; arithmetic produces an `Int`, not a `Bool`.",
                true,
            )
        }
    } else {
        OperandHelp::plain(
            "change both operands to `Int`; arithmetic is defined on `Int` only.",
            true,
        )
    }
}

/// Ordering comparisons with mismatched operands: the help names the operand edit.
/// Returns the help, whether it names replacing the other operand or both
/// operands of an enclosing comparison, and whether it carries the
/// statement alternative.
fn ordering_operand_help(lhs: HType, rhs: HType, context: Context) -> OperandHelp {
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let mixed = !unit_operand && lhs != rhs;
    if both_unit {
        OperandHelp::alternative(
            "the operator compares two `Int` operands: replace both `()` operands with `Int` expressions,",
            Alternative::Plural,
            false,
        )
    } else if unit_operand && (lhs == HType::Bool || rhs == HType::Bool) {
        OperandHelp::alternative(
            "replace the `()` operand with an `Int` expression and the other operand with an `Int` expression; a comparison compares two `Int` values,",
            Alternative::Singular,
            true,
        )
    } else if unit_operand {
        if matches!(
            context,
            Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
        ) {
            // Fixing the operand alone still leaves an `Int` where the
            // block must produce `()`.
            OperandHelp::alternative(
                "replace the `()` operand with an `Int` expression and print the result in a statement;",
                Alternative::Singular,
                false,
            )
        } else {
            OperandHelp::alternative(
                "replace the `()` operand with an `Int` expression,",
                Alternative::Singular,
                false,
            )
        }
    } else if mixed {
        OperandHelp::plain(
            "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
            true,
        )
    } else {
        OperandHelp::plain(
            "change both operands to `Int`; a comparison compares two `Int` values.",
            true,
        )
    }
}

/// Logical operators with mismatched operands: the help names the operand edit.
/// Returns the help, whether it names replacing the other operand or both
/// operands of an enclosing comparison, and whether it carries the
/// statement alternative.
fn logical_operand_help(lhs: HType, rhs: HType) -> OperandHelp {
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let both_int = lhs == HType::Int && rhs == HType::Int;
    if both_unit {
        OperandHelp::alternative(
            "the operator needs two `Bool` operands: replace both `()` operands with `Bool` expressions,",
            Alternative::Plural,
            false,
        )
    } else if unit_operand
        && (lhs != HType::Unit && lhs != HType::Bool || rhs != HType::Unit && rhs != HType::Bool)
    {
        OperandHelp::alternative(
            "the operator needs two `Bool` operands: replace the `()` operand with a `Bool` expression and the other operand with a comparison such as `0 < 1`,",
            Alternative::Singular,
            true,
        )
    } else if unit_operand {
        OperandHelp::alternative(
            "replace the `()` operand with a `Bool` expression,",
            Alternative::Singular,
            false,
        )
    } else if both_int {
        OperandHelp::instead(
            "compare the two `Int` values, as in `0 < 1`, to produce the `Bool` operands.",
            false,
        )
    } else {
        OperandHelp::plain(
            "make both operands `Bool`; a comparison such as `0 < 1` produces a `Bool` from an `Int`.",
            true,
        )
    }
}

/// Equality operators with mismatched operands: the help names the operand edit.
/// Returns the help, whether it names replacing the other operand or both
/// operands of an enclosing comparison, and whether it carries the
/// statement alternative.
fn equality_operand_help(lhs: HType, rhs: HType) -> OperandHelp {
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let mixed = !unit_operand && lhs != rhs;
    if unit_operand && (lhs == HType::Int || lhs == HType::Bool) {
        OperandHelp::alternative(
            format!("replace the `()` operand with {},", operand_article(lhs)),
            Alternative::Singular,
            false,
        )
    } else if unit_operand && (rhs == HType::Int || rhs == HType::Bool) {
        OperandHelp::alternative(
            format!("replace the `()` operand with {},", operand_article(rhs)),
            Alternative::Singular,
            false,
        )
    } else if both_unit {
        OperandHelp::alternative(
            "replace both `()` operands with expressions of the same type, either `Int` or `Bool`,",
            Alternative::Plural,
            false,
        )
    } else if unit_operand {
        OperandHelp::alternative(
            "replace the `()` operand with an `Int` or `Bool` expression,",
            Alternative::Singular,
            false,
        )
    } else if mixed {
        OperandHelp::plain(
            "make both operands the same type, either `Int` or `Bool`; no operator in M1 accepts an `Int` and a `Bool` together.",
            true,
        )
    } else {
        OperandHelp::plain(
            "change both operands to the same type, either `Int` or `Bool`.",
            true,
        )
    }
}

/// The help for a binary operator whose operands do not match its rule
/// while its own result fits the surrounding position: an edit that fixes
/// the operands and keeps the result type, whether the help already names
/// replacing the other operand (or both operands) of an enclosing
/// comparison, and whether the help carries the statement alternative.
pub(super) fn binary_operand_help(
    op: BinOp,
    lhs: HType,
    rhs: HType,
    context: Context,
    required: Option<HType>,
) -> OperandHelp {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            arithmetic_operand_help(lhs, rhs, context, required)
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => ordering_operand_help(lhs, rhs, context),
        BinOp::And | BinOp::Or => logical_operand_help(lhs, rhs),
        BinOp::Eq | BinOp::Ne => equality_operand_help(lhs, rhs),
    }
}

/// The operand help of a binary operator whose result type cannot satisfy the
/// surrounding position: the operand edit plus the position step, whether the
/// help already names replacing the sibling operand, and whether it carries a
/// statement alternative to rewrite.

pub(super) fn result_operand_help(
    op: BinOp,
    lhs: HType,
    rhs: HType,
    context: Context,
    needed: HType,
) -> OperandHelp {
    let symbol = op.symbol();
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let both_bool = lhs == HType::Bool && rhs == HType::Bool;
    let result = HType::binary_result(op);
    // Whether the help already names replacing the other operand or both
    // operands is decided by the branch that writes it, so a later step reads
    // the fact instead of the sentence.
    if needed == HType::Unit {
        // The operator's result cannot be a unit value: fix the operands and
        // then perform the position's step (print the result in a statement,
        // or write `return;` after printing).
        let (_, kind) = outer_value_need(context).unwrap_or((needed, NeedKind::Tail));
        let (source, produces) = binary_source(op);
        let step = outer_need_step(kind, needed, result, source, produces);
        let step = step.clause();
        let fix = operand_fix_phrase(op);
        return OperandHelp::plain(continue_step(fix, step), true);
    }
    if let Some(non_scalar) = nonscalar_result_position_help(symbol, result, needed) {
        return non_scalar;
    }
    if result == HType::Bool {
        return OperandHelp::instead(
            format!(
                "`{symbol}` produces a `Bool`, but an `Int` value is required here, so write an `Int` expression."
            ),
            false,
        );
    }
    if result == HType::Int
        && matches!(
            context,
            Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
        )
    {
        // An arithmetic operator in a unit tail produces an Int, not a unit
        // value: fix the operands, then print the result in a statement.
        let fix = operand_fix_phrase(op);
        return OperandHelp::plain(
            format!(
                "{fix}, then print the result in a statement, because the block's value must be `()`."
            ),
            true,
        );
    }
    if both_bool {
        return OperandHelp::plain(
            "write `==` or `!=` to compare the two `Bool` values, or replace both operands with `Int` values and compare the result, as in `1 + 0 > 0`.",
            true,
        );
    }
    if both_unit {
        return OperandHelp::alternative(
            "replace both `()` operands with `Int` expressions and compare the result, as in `1 + 0 > 0`,",
            Alternative::Plural,
            false,
        );
    }
    if unit_operand
        && (lhs != HType::Unit && lhs != HType::Int || rhs != HType::Unit && rhs != HType::Int)
    {
        return OperandHelp::alternative(
            "replace the `()` operand with an `Int` expression and the other operand with an `Int` expression, then compare the result, as in `1 + 0 > 0`,",
            Alternative::Singular,
            true,
        );
    }
    if unit_operand {
        return OperandHelp::alternative(
            "replace the `()` operand with an `Int` expression and compare the result, as in `1 + 0 > 0`,",
            Alternative::Singular,
            false,
        );
    }
    OperandHelp::plain(
        format!(
            "make both operands `Int` and compare the result, as in `1 + 0 > 0`; `{symbol}` produces an `Int`, so compare it to get a `Bool`."
        ),
        true,
    )
}

/// The position help when the surrounding position requires a record or
/// closed variant, which no built-in operator result (`Int` or `Bool`) can
/// ever satisfy: even comparing an arithmetic result to get `Bool` would
/// still fail, so name the value type the position actually needs (REQ-072).
fn nonscalar_result_position_help(
    symbol: &str,
    result: HType,
    needed: HType,
) -> Option<OperandHelp> {
    if needed == HType::Unit || matches!(needed, HType::Int | HType::Bool) {
        return None;
    }
    Some(OperandHelp::instead(
        format!(
            "`{symbol}` produces {}, but {} value is required here, so write {}",
            type_article(result),
            type_article(needed),
            operand_article(needed)
        ),
        false,
    ))
}

/// The phrase that makes both operands of `op` acceptable.
fn operand_fix_phrase(op: BinOp) -> &'static str {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            "make both operands `Int`"
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            "replace both operands with `Int` expressions"
        }
        BinOp::And | BinOp::Or => "make both operands `Bool`",
        BinOp::Eq | BinOp::Ne => "make both operands the same type, either `Int` or `Bool`",
    }
}
