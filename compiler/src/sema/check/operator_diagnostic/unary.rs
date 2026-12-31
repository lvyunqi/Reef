//! Unary operator operand wording and position-step clauses for `E1104`.
use super::*;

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
pub(super) fn unary_operand_help(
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
    if let Some(needed) = required
        && needed != wanted_ty
    {
        if wanted_ty == HType::Bool && needed == HType::Int {
            return Some(
                "`!` produces a `Bool`, but an `Int` value is required here, so write an `Int` expression instead."
                    .to_string(),
            );
        }
        if wanted_ty == HType::Int && needed == HType::Bool {
            return Some(
                "`-` produces an `Int`, but a `Bool` value is required here, so write a `Bool` expression instead, such as a comparison `0 < 1`."
                    .to_string(),
            );
        }
        // Non-scalar (or otherwise non-special-cased) positions: name the
        // type the position actually requires instead of claiming it needs
        // `Int` or `Bool` (REQ-072).
        return Some(format!(
            "`{symbol}` produces {}, but {} value is required here, so write {} instead.",
            type_article(wanted_ty),
            type_article(needed),
            operand_article(needed)
        ));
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
