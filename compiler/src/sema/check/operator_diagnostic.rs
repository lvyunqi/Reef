//! Operator operand diagnostics for the semantic checker.
//!
//! The builders here explain a unary or binary operator whose operand
//! type does not fit, and the tail or return type mismatch of an operator
//! expression at the surrounding position.

use super::*;
use crate::diag::RepairAction;
use crate::source::Span;

#[path = "operator_diagnostic/binary.rs"]
mod binary;
#[path = "operator_diagnostic/operand.rs"]
mod operand;
#[path = "operator_diagnostic/position.rs"]
mod position;
#[path = "operator_diagnostic/record.rs"]
mod record;
#[path = "operator_diagnostic/unary.rs"]
mod unary;

use binary::binary_operand_result_help;
use operand::{
    StatementAlternative, binary_operand_help, rewrite_statement_alternative,
    statement_operand_type,
};
pub(super) use position::{
    mismatch_in_operator_position, type_mismatch_in_return, type_mismatch_in_tail,
    type_mismatch_in_unit_tail_with_bare_return,
};
use record::record_operand_diagnostic;
use unary::unary_operand_help;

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
