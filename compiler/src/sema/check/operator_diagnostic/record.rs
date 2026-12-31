//! Record and closed-variant operand diagnostic wording for binary operators.
use super::*;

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
pub(super) fn record_operand_diagnostic(operands: &BinaryOperands, context: Context) -> Diagnostic {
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
