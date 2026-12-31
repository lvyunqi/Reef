//! Unit-expression (`E1105`) diagnostics and operand-cut unit wording.
use super::*;

/// The type-mismatch diagnostic for `return expr;` in a function that
/// returns unit. No expression of type `()` can be a return operand
/// (`return g();` is E1105), so suggesting "produce ()" would lead to
/// another error; the help says to drop the value or declare a return type.
pub(in crate::sema::check) fn type_mismatch_in_unit_return(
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
        format!(
            "write `return;` without a value, or declare the function with `-> {}` and give every completing path a value of that type.",
            found.name()
        ),
    )
}

/// E1105 for a unit-valued expression written as the operand of `return`
/// in a function that returns unit (or in `main`). No expression of type
/// `()` can be a return operand, so "call a function that returns a value"
/// would lead to E1101 or E1107; the help names the statement form, `return;`,
/// and the option of declaring a return type instead.
pub(in crate::sema::check) fn unit_in_unit_return(
    location: Location,
    parenthesised: bool,
) -> Diagnostic {
    let help = if parenthesised {
        "write `return;` without a value, or remove the parentheses around the call and run it as a statement before returning."
    } else {
        "write `return;` without a value, or call the function as a statement before returning."
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot be used as the operand of `return`.",
        help,
    )
}

pub(in crate::sema::check) fn unit_where_value_in(
    location: Location,
    context: Context,
) -> Diagnostic {
    match context {
        Context::Tail(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        ),
        Context::ExpectedInit(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        ),
        Context::Expected(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then supply an expression of type `{}` here.",
                expected.name()
            ),
        ),
        Context::Operand(wanted) => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                wanted.name()
            ),
            format!(
                "call the function as a separate statement first, then use {} here.",
                operand_article(wanted)
            ),
        ),
        Context::OperandSame(Some(ty), wrapped) if ty != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                ty.name()
            ),
            if wrapped {
                format!(
                    "remove the parentheses around the call, call it as a separate statement first, then use {} here.",
                    operand_article(ty)
                )
            } else {
                format!(
                    "call the function as a separate statement first, then use {} here.",
                    operand_article(ty)
                )
            },
        ),
        Context::OperandSame(Some(HType::Unit), wrapped) => {
            let unwrap = if wrapped {
                "remove the parentheses around the call, "
            } else {
                ""
            };
            Diagnostic::new(
                codes::E1105,
                location,
                "expression produces no value",
                "the expression has type `()`, so it cannot be used where a value is required.",
                format!(
                    "{unwrap}call both operands as statements first and compare two values of the same type, because neither `()` operand can be compared."
                ),
            )
            .with_sibling_operand(true)
        }
        Context::OperandCut { .. } => unit_where_value_operand_cut(location, context),
        _ => unit_where_value(location),
    }
}

/// E1105 for an expression in the operand of an operator whose own result
/// cannot satisfy the surrounding position: the operand or sibling fix and
/// the outer position step, with the sibling fact recorded.
pub(in crate::sema::check) fn unit_where_value_operand_cut(
    location: Location,
    context: Context,
) -> Diagnostic {
    let Context::OperandCut {
        wanted,
        peer,
        peer_wrapped,
        result,
        own,
        needed,
        kind,
        source,
        produces,
    } = context
    else {
        return unit_where_value(location);
    };
    let step = outer_need_step(kind, needed, result, source, produces);
    let reason = match wanted {
        Some(ty) => format!(
            "the expression has type `()`, so it cannot be used where `{}` is required.",
            ty.name()
        ),
        None => "the expression has type `()`, so it cannot be used where a value is required."
            .to_string(),
    };
    let cut = UnitOperandCut {
        step: step.clause(),
        own,
        peer_wrapped,
    };
    let (help, names_sibling) = unit_operand_cut_help(&cut, wanted, peer);
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
}

pub(in crate::sema::check) struct UnitOperandCut<'a> {
    step: &'a str,
    own: HType,
    peer_wrapped: bool,
}

/// The unit expression's operand-cut help for the operator's required operand
/// type and sibling operand; returns the help and whether it names replacing
/// the sibling operand.
pub(in crate::sema::check) fn unit_operand_cut_help(
    cut: &UnitOperandCut<'_>,
    wanted: Option<HType>,
    peer: Option<HType>,
) -> (String, bool) {
    let UnitOperandCut {
        step,
        own,
        peer_wrapped,
    } = *cut;
    match (wanted, peer) {
        (Some(ty), Some(HType::Unit)) => {
            let unwrap = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            (
                and_step(
                    &format!(
                        "call the function as a separate statement first, then use {} as the operand, {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                        operand_article(ty),
                        operand_article(ty)
                    ),
                    step,
                ),
                true,
            )
        }
        (Some(ty), Some(other)) if other != HType::Unit && other != ty => (
            and_step(
                &format!(
                    "call the function as a separate statement first, then use {} as the operand and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                    operand_article(ty),
                    other.name(),
                    operand_article(ty)
                ),
                step,
            ),
            true,
        ),
        (None, Some(other)) if other != HType::Unit && other != own => (
            and_step(
                &format!(
                    "call the function as a separate statement first, then use {} here and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                    operand_article(own),
                    other.name(),
                    operand_article(own)
                ),
                step,
            ),
            true,
        ),
        (Some(ty), _) => (
            and_step(
                &format!(
                    "call the function as a separate statement first, then use {} here",
                    operand_article(ty)
                ),
                step,
            ),
            false,
        ),
        (None, Some(HType::Unit)) => {
            let unwrap = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            (
                and_step(
                    &format!(
                        "call the function as a separate statement first, {unwrap}call the `()` operand as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                    ),
                    step,
                ),
                false,
            )
        }
        (None, Some(ty)) => (
            and_step(
                &format!(
                    "call the function as a separate statement first, then use {} here",
                    operand_article(ty)
                ),
                step,
            ),
            false,
        ),
        (None, None) => (
            and_step(
                "call the function as a separate statement first, then use a value here",
                step,
            ),
            false,
        ),
    }
}

/// E1105 for a unit-valued unannotated `let` initializer. A parenthesised
/// expression moved to a statement as `(g());` would be E0202, so the help
/// says to drop the parentheses first. An annotated `let`
/// goes through `unit_where_value_parenthesised` with `Expected`, which
/// keeps the expected type in the help.
pub(in crate::sema::check) fn unit_where_value_for_init(
    location: Location,
    init: &ast::Expr,
) -> Diagnostic {
    // Moving the call to a statement drops the initializer, so the help names
    // the value that keeps the binding instead of only saying to use the
    // expression as a statement.
    if is_parenthesised(init) {
        return Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            "the expression has type `()`, so it cannot initialize a variable.",
            "remove the parentheses around the call, call it as a statement first, then initialize the variable with a value such as `0`.",
        );
    }
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot initialize a variable.",
        "call the function as a statement first, then initialize the variable with a value such as `0`.",
    )
}

/// E1105 for a unit-valued expression that is wrapped in parentheses where a
/// value is required. Moving `(g());` verbatim to statement position would
/// be E0202, because an expression statement must be an unwrapped call
/// (REQ-014); the help says to drop the parentheses first and still supply
/// the value the position needs.
pub(in crate::sema::check) fn unit_where_value_parenthesised(
    location: Location,
    context: Context,
    wrapped: &ast::Expr,
) -> Diagnostic {
    if !is_parenthesised(wrapped) {
        return unit_where_value_in(location, context);
    }
    match context {
        Context::ExpectedInit(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        ),
        Context::Expected(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then supply a value of type `{}` here.",
                expected.name()
            ),
        ),
        Context::Value | Context::Discarded => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            "the expression has type `()`, so it cannot be used where a value is required.",
            "remove the parentheses around the call, run it as a statement first, then supply a value such as `0` or `false` here.",
        ),
        Context::Tail(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        ),
        Context::Return(needed) if needed != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                needed.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then return a value of type `{}`.",
                needed.name()
            ),
        ),
        _ => unit_where_value_in(location, context),
    }
}

/// E1105 for a unit value in the operand of `return` in a function that
/// returns a value: the operand will not come back, so the help names the
/// value to return and, for a parenthesised call, the statement step first.
pub(in crate::sema::check) fn unit_return_where_value(
    location: Location,
    needed: HType,
    parenthesised: bool,
) -> Diagnostic {
    let help = if parenthesised {
        format!(
            "remove the parentheses around the call, run it as a statement first, then return a value of type `{}`.",
            needed.name()
        )
    } else {
        format!(
            "call the function as a statement first, then return a value of type `{}`.",
            needed.name()
        )
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        format!(
            "the expression has type `()`, so it cannot be used where `{}` is required.",
            needed.name()
        ),
        help,
    )
}

pub(in crate::sema::check) fn unit_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot be used where a value is required.",
        "call a function that returns a value here, or use this expression as a statement instead.",
    )
}

pub(in crate::sema::check) fn missing_value_at_name(
    location: &Location,
    name: &str,
    return_type: HType,
) -> Diagnostic {
    missing_value_with_label(location, name, return_type.name())
}

/// Same as `missing_value_at_name` for a non-`HType` return type label (such
/// as a generic `T` or `Option<T>` during template precheck), never an `Int`
/// placeholder.
pub(in crate::sema::check) fn missing_value_with_label(
    location: &Location,
    name: &str,
    return_type_name: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1107,
        *location,
        format!("function `{name}` may complete without a value"),
        format!(
            "the body declares the return type `{}` but can reach its closing brace, where it produces no value.",
            return_type_name
        ),
        format!(
            "add a tail expression of type `{}`, or make every path return a value.",
            return_type_name
        ),
    )
}
