//! Operator result type mismatch diagnostics at function tails and `return`.
use super::*;

/// The type-mismatch diagnostic for an operator whose own result type cannot
/// satisfy a non-unit function tail: the operands may be valid, but the whole
/// expression still produces the wrong type, so the help names the value the
/// function needs.
pub(in crate::sema::check) fn mismatch_in_operator_position(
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
pub(in crate::sema::check) fn type_mismatch_in_tail(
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
pub(in crate::sema::check) fn type_mismatch_in_return(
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
pub(in crate::sema::check) fn type_mismatch_in_unit_tail_with_bare_return(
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
