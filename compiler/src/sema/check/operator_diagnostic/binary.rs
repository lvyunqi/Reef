//! Binary operator result-mismatch and enclosing-cut diagnostic builders.
use super::operand::{
    StatementAlternative, result_operand_help, rewrite_statement_alternative,
    statement_operand_type,
};
use super::*;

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

/// The diagnostic for a binary operator whose own result type cannot
/// satisfy the surrounding position (`needed != result`): the help names
/// the operand fix plus the position step, and a replacement for the
/// whole operator inside an enclosing operand.
pub(super) fn binary_operand_result_help(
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
