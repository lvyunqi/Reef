//! Operator operand diagnostics for the semantic checker.
//!
//! The builders here explain a unary or binary operator whose operand
//! type does not fit, and the tail or return type mismatch of an operator
//! expression at the surrounding position.

use super::*;
use crate::diag::RepairAction;
use crate::source::Span;

/// Lowercases the first character of `text`, for a sentence embedded after
/// a prefix such as "remove the parentheses around the call and ".
pub(super) fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub(super) fn bad_unary_operand(
    location: Location,
    op: UnOp,
    operand: HType,
    context: Context,
    operand_wrapped: bool,
    operand_span: Span,
) -> Diagnostic {
    let (symbol, wanted) = match op {
        UnOp::Neg => ("-", "Int"),
        UnOp::Not => ("!", "Bool"),
    };
    let (help, replacement) =
        unary_operand_help(op, symbol, wanted, operand, context, operand_wrapped);
    let diagnostic = Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}`",
            operand.name()
        ),
        format!("the `{symbol}` operator requires an operand of type `{wanted}`."),
        help,
    );
    // When the sentence names replacing the operand with a literal of the
    // operator's operand type, the replacement is recorded as a structured
    // action over the operand's own byte span, so applying it substitutes
    // exactly that operand and leaves the rest of the expression alone.
    if let Some(text) = replacement {
        diagnostic.with_repair(RepairAction::Replace {
            start: operand_span.start,
            end: operand_span.end,
            text: text.to_string(),
        })
    } else {
        diagnostic
    }
}

/// The enclosing operator's step and wanted operand type when a unary
/// expression is an operand of a cut, so replacing the whole expression
/// produces that operand type rather than the outer operator's result.
fn unary_cut_step(context: Context) -> Option<(String, Option<HType>)> {
    let Context::OperandCut {
        wanted: enclosing_wanted,
        needed,
        kind,
        source,
        produces,
        result: outer_result,
        ..
    } = context
    else {
        return None;
    };
    let step = outer_need_step(kind, needed, outer_result, source, produces);
    Some((step.clause().to_string(), enclosing_wanted))
}

/// The help sentence for a unary operator whose operand does not fit,
/// together with the literal that replaces the operand when the sentence
/// names that single mechanical edit. A sentence that also moves a call to
/// a statement, prints the result or asks for another expression returns
/// `None`, so the diagnostic stays prose-only.
fn unary_operand_help(
    op: UnOp,
    symbol: &'static str,
    wanted: &'static str,
    operand: HType,
    context: Context,
    operand_wrapped: bool,
) -> (String, Option<&'static str>) {
    let wanted_ty = HType::unary_operand(op);
    let unit_position = matches!(
        context,
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
    );
    let condition = context == Context::Condition;
    if let Some(help) =
        unary_operand_position_help(symbol, wanted, wanted_ty, operand, context, operand_wrapped)
    {
        return (help, None);
    }
    if operand == HType::Unit {
        let unwrap = if operand_wrapped {
            "remove the parentheses around the call, "
        } else {
            ""
        };
        let value = sample_value(wanted_ty);
        let base = format!(
            "replace the `()` operand with an expression of type `{wanted}`, or {unwrap}call the function as a separate statement first and use a value such as `{value}` as the operand"
        );
        if condition {
            return (
                format!("{base}, then write a `Bool` condition such as `0 < 1`."),
                None,
            );
        }
        if unit_position {
            return (
                format!(
                    "{base}, then print the result in a statement, because the block's value must be `()`."
                ),
                None,
            );
        }
        return (format!("{base}."), None);
    }
    // The replacement is recorded only when the surrounding position
    // already accepts the operator's own result type: a position that
    // places no requirement (`Value`, `Init`) or one that requires exactly
    // `wanted_ty`. A comparison whose sibling is unit or whose type is
    // still unknown needs another edit beside this one, so one literal
    // replacement would not make the program check and the diagnostic
    // stays prose-only.
    let position_fits = match required_type(context) {
        Some(needed) => needed == wanted_ty,
        None => matches!(context, Context::Value | Context::Init),
    };
    let replacement = position_fits.then_some(sample_value(wanted_ty));
    if op == UnOp::Neg && operand == HType::Bool {
        // A Bool operand of `-` is usually a comparison; there is no
        // operator that accepts a Bool here, so the help names the Int
        // value to negate instead. The replacement is the Int literal the
        // operand becomes, so the action matches the sentence's edit.
        return (
            "replace the operand with the `Int` value to negate, such as a variable or a literal, because a `Bool` has no negated form."
                .to_string(),
            replacement,
        );
    }
    (
        format!(
            "change the operand to `{wanted}`, because `{symbol}` is defined only on `{wanted}`."
        ),
        replacement,
    )
}

/// The help for a unary operand decided before the operand's own type is
/// considered: an enclosing cut, a unit `return` or tail, or an operator
/// result that cannot satisfy the surrounding position. `None` when the
/// operand's own type decides the sentence instead.
fn unary_operand_position_help(
    symbol: &'static str,
    wanted: &'static str,
    wanted_ty: HType,
    operand: HType,
    context: Context,
    operand_wrapped: bool,
) -> Option<String> {
    let required = required_type(context);
    let unit_position = matches!(
        context,
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
    );
    // The enclosing operator's required operand type, when this expression
    // is an operand of a cut: replacing the whole operator expression must
    // produce that type, not the outer operator's result.
    if let Some((step, enclosing_wanted)) = unary_cut_step(context) {
        return Some(unary_cut_help(UnaryCut {
            symbol,
            wanted,
            wanted_ty,
            operand,
            operand_wrapped,
            step,
            enclosing_wanted,
        }));
    }
    // No operator in M1 accepts a unit operand, so the generic "use an
    // operator that accepts ()" advice would always fail again; a unit
    // operand comes from a call or print that belongs in its own statement.
    // When the operator's own result cannot satisfy the surrounding
    // position (`if -true {}`, `fn main() { !1 }`), fixing the operand would
    // still fail there, so the help names the type the position needs or
    // the print step.
    if context == Context::Return(HType::Unit) {
        return Some(format!(
            "change the operand to `{wanted}`, print the result in a statement, and write `return;` without a value."
        ));
    }
    if unit_position {
        return Some(format!(
            "change the operand to `{wanted}` and print the result in a statement, because the block's value must be `()`."
        ));
    }
    if required.is_some_and(|needed| needed != wanted_ty) {
        if wanted_ty == HType::Bool {
            return Some(
                "`!` produces a `Bool`, but an `Int` value is required here, so write an `Int` expression instead."
                    .to_string(),
            );
        }
        return Some(
            "`-` produces an `Int`, but a `Bool` value is required here, so write a `Bool` expression instead, such as a comparison `0 < 1`."
                .to_string(),
        );
    }
    None
}

/// The inputs of `unary_cut_help()`.
struct UnaryCut {
    symbol: &'static str,
    wanted: &'static str,
    wanted_ty: HType,
    operand: HType,
    operand_wrapped: bool,
    step: String,
    enclosing_wanted: Option<HType>,
}

/// The help for a unary operand inside an operator whose own result cannot
/// satisfy the surrounding position: replace the whole unary expression with
/// the enclosing operand type (or the wanted operand type), then continue
/// with the enclosing position's step.
fn unary_cut_help(cut: UnaryCut) -> String {
    let UnaryCut {
        symbol,
        wanted,
        wanted_ty,
        operand,
        operand_wrapped,
        step,
        enclosing_wanted,
    } = cut;
    if let Some(ty) = enclosing_wanted
        && ty != wanted_ty
    {
        // The enclosing operator needs another type of this expression:
        // fixing only this operand still leaves a wrong operand for it.
        return continue_step(
            &format!(
                "replace the `{symbol}` expression with an expression of type `{}`",
                ty.name()
            ),
            &step,
        );
    }
    if operand == HType::Unit {
        // Moving the call to a statement removes the operand, so the
        // replacement value is named as well.
        let unwrap = if operand_wrapped {
            "remove the parentheses around the call, "
        } else {
            ""
        };
        return continue_step(
            &format!(
                "replace the `()` operand with an expression of type `{wanted}`, or {unwrap}call the function as a separate statement first and use an expression of type `{wanted}` such as `{}` as the operand",
                sample_value(wanted_ty)
            ),
            &step,
        );
    }
    continue_step(&format!("change the operand to `{wanted}`"), &step)
}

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
    fn clause(self) -> &'static str {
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
struct OperandHelp {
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
struct StatementAlternative {
    context: Context,
    result: HType,
    lhs_unit_wrapped: bool,
    rhs_unit_wrapped: bool,
    operand_type: Option<HType>,
}

/// A binary-operand help after its statement alternative is rendered for
/// the surrounding position: the sentence with the alternative clause
/// resolved or retained, an appended `instead` still deferred, and the
/// sibling and step facts for the caller.
struct RewrittenHelp {
    help: String,
    /// Whether the rewritten help already names the position's final step.
    handled_step: bool,
    /// Whether the help names replacing the other operand or both operands
    /// of an enclosing comparison, either before or after the rewrite.
    names_sibling: bool,
    /// Whether the sentence ends with `instead` when no further step is
    /// appended; a rewrite or an appended step clears it.
    ends_instead: bool,
}

impl RewrittenHelp {
    /// The sentence to report: a help still flagged `instead` gets the word
    /// before its final period, and one that already ends with its step keeps
    /// its period.
    fn into_sentence(self) -> String {
        if self.ends_instead {
            format!("{} instead.", self.help.trim_end_matches('.'))
        } else {
            self.help
        }
    }
}

/// Renders the statement alternative for a binary-operand help in the
/// surrounding position: a help carrying the alternative clause either
/// replaces it with the position's complete edit or keeps it, and every
/// other help is returned unchanged. Returns the help with any clause it
/// keeps already rendered (the trailing `instead` still deferred), whether
/// the position's final step is included, and whether the help names
/// replacing the sibling operand.
fn rewrite_statement_alternative(
    alternative: StatementAlternative,
    help: OperandHelp,
) -> RewrittenHelp {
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
    match clause {
        Some(_) if !replacement.is_empty() => RewrittenHelp {
            help: format!("{text} {replacement}"),
            handled_step,
            names_sibling: base_names_sibling || replacement_names_sibling,
            ends_instead: false,
        },
        Some(clause) => RewrittenHelp {
            help: format!("{text} {}.", clause.clause()),
            handled_step: false,
            names_sibling: base_names_sibling,
            ends_instead,
        },
        None => RewrittenHelp {
            help: text,
            handled_step: false,
            names_sibling: base_names_sibling,
            ends_instead,
        },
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
fn statement_operand_type(op: BinOp, lhs: HType, rhs: HType) -> Option<HType> {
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
fn binary_operand_help(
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

/// The operands of a binary operator that does not accept them, with the
/// node location and wrapped flags the help needs.
#[derive(Clone, Copy)]
pub(super) struct BinaryOperands {
    pub(super) location: Location,
    pub(super) op: BinOp,
    pub(super) lhs: HType,
    pub(super) rhs: HType,
    pub(super) lhs_wrapped: bool,
    pub(super) rhs_wrapped: bool,
}

/// The replacement help for an operator inside a conflicting enclosing
/// operand: the whole operator expression is replaced with the enclosing
/// operand type, plus whatever step the enclosing position still needs.
fn operand_cut_result_help(
    operands: &BinaryOperands,
    context: Context,
    needed: HType,
    reason: &str,
    enclosing_wanted: HType,
) -> Diagnostic {
    let BinaryOperands {
        location,
        op,
        lhs,
        rhs,
        ..
    } = *operands;
    let symbol = op.symbol();
    let result = HType::binary_result(op);
    // The enclosing operator needs another operand type for this expression;
    // fixing this operator's operands alone leaves it wrong. The replacement
    // type is that operand type, not the enclosing operator's result.
    let (_, kind) = outer_value_need(context).unwrap_or((needed, NeedKind::Tail));
    let (outer_source, outer_produces) = match context {
        Context::OperandCut {
            source, produces, ..
        } => (source, produces),
        _ => binary_source(op),
    };
    let step = outer_need_step(kind, needed, result, outer_source, outer_produces);
    let step = step.clause();
    let replace = continue_step(
        &format!(
            "replace the `{symbol}` expression with {} instead",
            operand_article(enclosing_wanted)
        ),
        step,
    );
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        replace,
    )
}

/// The operand help of a binary operator whose result type cannot satisfy the
/// surrounding position: the operand edit plus the position step, whether the
/// help already names replacing the sibling operand, and whether it carries a
/// statement alternative to rewrite.
fn result_operand_help(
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

/// The diagnostic for a binary operator whose own result type cannot
/// satisfy the surrounding position (`needed != result`): the help names
/// the operand fix plus the position step, and a replacement for the
/// whole operator inside an enclosing operand.
fn binary_operand_result_help(
    operands: &BinaryOperands,
    context: Context,
    needed: HType,
    reason: &str,
) -> Diagnostic {
    let BinaryOperands {
        location,
        op,
        lhs,
        rhs,
        lhs_wrapped,
        rhs_wrapped,
    } = *operands;
    let symbol = op.symbol();
    let result = HType::binary_result(op);
    if let Context::OperandCut {
        wanted: Some(enclosing_wanted),
        ..
    } = context
        && enclosing_wanted != result
    {
        return operand_cut_result_help(operands, context, needed, reason, enclosing_wanted);
    }
    let help = result_operand_help(op, lhs, rhs, context, needed);
    let operand_type = statement_operand_type(op, lhs, rhs);
    let rewritten = rewrite_statement_alternative(
        StatementAlternative {
            context,
            result,
            lhs_unit_wrapped: lhs == HType::Unit && lhs_wrapped,
            rhs_unit_wrapped: rhs == HType::Unit && rhs_wrapped,
            operand_type,
        },
        help,
    );
    let names_sibling = rewritten.names_sibling;
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        rewritten.into_sentence(),
    )
    .with_sibling_operand(names_sibling)
}

/// The operand edit phrase for a record operand of an operator that needs
/// `wanted` on both sides.
fn record_fix_phrase(
    wanted: HType,
    lhs: HType,
    rhs: HType,
    lhs_record: bool,
    rhs_record: bool,
) -> String {
    let (article, target) = if wanted == HType::Int {
        ("an `Int`", HType::Int)
    } else {
        ("a `Bool`", HType::Bool)
    };
    match (lhs_record, rhs_record) {
        (true, true) => format!("replace both record operands with {article} expressions."),
        (true, false) if rhs == target => {
            format!(
                "replace the `{}` operand with {article} expression.",
                lhs.name()
            )
        }
        (true, false) => format!(
            "replace the `{}` operand with {article} expression and the other operand with {article} expression.",
            lhs.name()
        ),
        (false, true) if lhs == target => {
            format!(
                "replace the `{}` operand with {article} expression.",
                rhs.name()
            )
        }
        (false, true) => format!(
            "replace the `{}` operand with {article} expression and the other operand with {article} expression.",
            rhs.name()
        ),
        (false, false) => format!("replace both operands with {article} expressions."),
    }
}

/// The operand edit phrase for a record operand of `==` or `!=`.
fn record_equality_fix_phrase(
    lhs: HType,
    rhs: HType,
    lhs_record: bool,
    rhs_record: bool,
) -> String {
    let other = |ty: HType| match ty {
        HType::Int => Some("an `Int`"),
        HType::Bool => Some("a `Bool`"),
        _ => None,
    };
    match (lhs_record, rhs_record) {
        (true, true) => "compare a field of each record instead, or replace both record operands with values of the same type, either `Int` or `Bool`.".to_string(),
        (true, false) => match other(rhs) {
            Some(article) => {
                format!("replace the `{}` operand with {article} expression.", lhs.name())
            }
            None => format!(
                "replace the `{}` operand with an `Int` or `Bool` expression.",
                lhs.name()
            ),
        },
        (false, true) => match other(lhs) {
            Some(article) => {
                format!("replace the `{}` operand with {article} expression.", rhs.name())
            }
            None => format!(
                "replace the `{}` operand with an `Int` or `Bool` expression.",
                rhs.name()
            ),
        },
        (false, false) => "compare two values of the same type, either `Int` or `Bool`.".to_string(),
    }
}

/// The E1104 diagnostic for a binary operator with a record operand:
/// records have no automatic operators or equality, so the help names the
/// operand edit and any step the surrounding position still needs.
fn record_operand_diagnostic(operands: &BinaryOperands, context: Context) -> Diagnostic {
    let BinaryOperands {
        location,
        op,
        lhs,
        rhs,
        ..
    } = *operands;
    let symbol = op.symbol();
    let result = HType::binary_result(op);
    if matches!(lhs, HType::Variant(_)) || matches!(rhs, HType::Variant(_)) {
        let need = match op {
            BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Rem
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge => "an `Int` expression",
            BinOp::And | BinOp::Or => "a `Bool` expression",
            BinOp::Eq | BinOp::Ne => "a scalar `Int` or `Bool` expression",
        };
        return Diagnostic::new(
            codes::E1104,
            location,
            format!(
                "operator `{symbol}` cannot be applied to `{}` and `{}`",
                lhs.name(),
                rhs.name()
            ),
            format!(
                "closed variants and `Option` values have no `{symbol}` operator; only `Int` and `Bool` support Reef's built-in operators."
            ),
            format!(
                "replace the variant operand with {need}, or match the variant and apply the operator to its scalar payload."
            ),
        );
    }
    let lhs_record = matches!(lhs, HType::Record(_));
    let rhs_record = matches!(rhs, HType::Record(_));
    let (reason, base) = match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => (
            format!(
                "the `{symbol}` operator requires two operands of type `Int`, and records have no arithmetic operators."
            ),
            record_fix_phrase(HType::Int, lhs, rhs, lhs_record, rhs_record),
        ),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => (
            format!(
                "the `{symbol}` operator compares two operands of type `Int`, and records have no ordering operators."
            ),
            record_fix_phrase(HType::Int, lhs, rhs, lhs_record, rhs_record),
        ),
        BinOp::And | BinOp::Or => (
            format!(
                "the `{symbol}` operator requires two operands of type `Bool`, and records have no logical operators."
            ),
            record_fix_phrase(HType::Bool, lhs, rhs, lhs_record, rhs_record),
        ),
        BinOp::Eq | BinOp::Ne => (
            format!(
                "the `{symbol}` operator compares only `Int` and `Bool` values, and records have no automatic equality."
            ),
            record_equality_fix_phrase(lhs, rhs, lhs_record, rhs_record),
        ),
    };
    let mut help = base;
    if let Some(needed) = required_type(context)
        && needed != result
    {
        let (_, kind) = outer_value_need(context).unwrap_or((needed, NeedKind::Tail));
        let (source, produces) = binary_source(op);
        let step = outer_need_step(kind, needed, result, source, produces);
        help = continue_step(&help, step.clause());
    }
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        help,
    )
    .with_sibling_operand(true)
}

/// Builds the E1104 diagnostic for a binary operator whose operand types do
/// not fit its rule in the given surrounding position.
pub(super) fn bad_binary_operands(operands: BinaryOperands, context: Context) -> Diagnostic {
    let BinaryOperands {
        location,
        op,
        lhs,
        rhs,
        lhs_wrapped,
        rhs_wrapped,
    } = operands;
    let required = required_type(context);
    let symbol = op.symbol();
    let result = HType::binary_result(op);
    if matches!(lhs, HType::Record(_) | HType::Variant(_))
        || matches!(rhs, HType::Record(_) | HType::Variant(_))
    {
        return record_operand_diagnostic(&operands, context);
    }
    // The reason is the operator's own rule, never a type the operator does
    // not require: `&&` and `||` require two `Bool` operands,
    // arithmetic and ordering require two `Int` operands, and `==` / `!=`
    // require both operands to have the same type.
    let reason = match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            format!("the `{symbol}` operator requires two operands of type `Int`.")
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            format!("the `{symbol}` operator compares two operands of type `Int`.")
        }
        BinOp::And | BinOp::Or => {
            format!("the `{symbol}` operator requires two operands of type `Bool`.")
        }
        BinOp::Eq | BinOp::Ne => {
            format!(
                "the `{symbol}` operator requires both operands to have the same type, either `Int` or `Bool`."
            )
        }
    };
    // When the operator's own result cannot satisfy the surrounding
    // position (`if true + false {}`, `fn f() -> Int { true && false }`),
    // fixing only the operands would still fail at the position; the help
    // names the type the position needs instead of a replacement that would
    // change the result type to the wrong one.
    if let Some(needed) = required
        && needed != result
    {
        return binary_operand_result_help(&operands, context, needed, &reason);
    }
    // The operands do not match the operator's own rule and the result type
    // is fine for the position: the help names an edit that fixes the
    // operands and keeps the result type.
    let help = binary_operand_help(op, lhs, rhs, context, required);
    // The operand edit alone can still leave a wrong result type for the
    // surrounding position: a comparison in a unit tail produces `Bool`, and
    // a condition needs a complete condition after moving a call to a
    // statement. The statement alternative is completed
    // first so it fills the hole it leaves and carries the final step.
    let operand_type = statement_operand_type(op, lhs, rhs);
    let mut rewritten = rewrite_statement_alternative(
        StatementAlternative {
            context,
            result,
            lhs_unit_wrapped: lhs == HType::Unit && lhs_wrapped,
            rhs_unit_wrapped: rhs == HType::Unit && rhs_wrapped,
            operand_type,
        },
        help,
    );
    if !rewritten.handled_step
        && let Some((needed, kind)) = outer_value_need(context)
        && needed != result
    {
        let (source, produces) = binary_source(op);
        let step = outer_need_step(kind, needed, result, source, produces);
        let step = step.clause();
        let base = rewritten.help.trim_end_matches('.');
        rewritten.help = continue_step(base, step);
        rewritten.ends_instead = false;
    }
    let names_sibling = rewritten.names_sibling;
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        rewritten.into_sentence(),
    )
    .with_sibling_operand(names_sibling)
}

/// The type-mismatch diagnostic for an operator whose own result type cannot
/// satisfy a non-unit function tail: the operands may be valid, but the whole
/// expression still produces the wrong type, so the help names the value the
/// function needs.
pub(super) fn mismatch_in_operator_position(
    location: Location,
    expected: HType,
    found: HType,
    op: BinOp,
    context: Context,
) -> Diagnostic {
    let (_, produces) = binary_source(op);
    // The position decides how the fix is described: a function tail wants
    // the tail replaced, a `return` operand wants a returned value, and any
    // other position wants an expression of the needed type.
    let help = match context {
        Context::Tail(_) => format!(
            "give the function a tail value of type `{}` or an explicit `return`, because {produces}.",
            expected.name()
        ),
        Context::Return(_) => format!(
            "return a value of type `{}`, because {produces}.",
            expected.name()
        ),
        _ => format!(
            "write {} here, or change the expected type to `{}`, because {produces}.",
            operand_article(expected),
            found.name()
        ),
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 at a function's tail. Changing the declared return type is only a
/// local edit when no `return` statement already returns a value of the old
/// type; otherwise that edit must also change every return.
pub(super) fn type_mismatch_in_tail(
    location: Location,
    expected: HType,
    found: HType,
    has_value_returns: bool,
    recursive: bool,
) -> Diagnostic {
    let help = if recursive {
        format!(
            "change the expression to produce `{}`; changing the return type would invalidate the recursive call in this function.",
            expected.name()
        )
    } else if has_value_returns {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}` and change every `return` statement to return a `{}` value.",
            expected.name(),
            found.name(),
            found.name()
        )
    } else {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        )
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 at the operand of `return`. Changing the declared return type must
/// also update any reachable tail or other value returns, so the help names
/// those edits when they exist.
pub(super) fn type_mismatch_in_return(
    location: Location,
    expected: HType,
    found: HType,
    body: BodySummary,
) -> Diagnostic {
    let recursive = body.recursive;
    let has_tail = body.has_tail && body.completes;
    // The current `return` is itself a value return; only another one or a
    // reachable tail needs a second edit when the return type changes.
    let has_other_returns = body.value_returns > 1;
    let help = if recursive {
        format!(
            "change the expression to produce `{}`; changing the return type would invalidate the recursive call in this function.",
            expected.name()
        )
    } else if has_tail || has_other_returns {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}` and update every other `return` and the function's tail to match.",
            expected.name(),
            found.name()
        )
    } else {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        )
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 for a value tail in a unit function that already contains a bare
/// `return;`: declaring a return type would break that return, so only the
/// local edit is offered.
pub(super) fn type_mismatch_in_unit_tail_with_bare_return(
    location: Location,
    found: HType,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!("type mismatch: expected `()`, found `{}`", found.name()),
        format!(
            "a value of type `{}` cannot be used where `()` is required; Reef has no implicit conversions.",
            found.name()
        ),
        "change the expression to produce `()`, or print the value in a statement; the function's bare `return;` keeps the unit return type."
            .to_string(),
    )
}
