//! Type, condition, discard, branch, assignment and control-flow diagnostic constructors.
use super::*;

pub(in crate::sema::check) fn type_mismatch(
    location: Location,
    expected: HType,
    found: HType,
) -> Diagnostic {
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
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        ),
    )
}

/// The type-mismatch diagnostic for a value in `return expr;` in `main`:
/// `main` has no return type to change, so the ordinary help would lead to
/// E1006. It says to remove the value or print it instead.
pub(in crate::sema::check) fn type_mismatch_in_main_return(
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
        "remove the value from `return`, or print it with `print(...)` instead.",
    )
}

/// The type-mismatch diagnostic for a `main` tail: `main` cannot declare a
/// return type, so the ordinary "change the expected type" help would lead
/// to E1006. It says to remove the value or print it instead.
pub(in crate::sema::check) fn type_mismatch_in_main(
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
        "remove the value from the end of `main`, or print it with `print(...)`.",
    )
}

pub(in crate::sema::check) fn non_bool_condition(
    location: Location,
    keyword: &str,
    found: HType,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1102,
        location,
        format!(
            "`{keyword}` condition must have type `Bool`, found `{}`",
            found.name()
        ),
        "a condition decides whether a block runs, so it must be a `Bool`.",
        "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    )
}

/// The M2 diagnostic for a discarded position that produces a non-unit
/// value instead of a unit result (RFC 0007 REQ-002): an expression
/// statement or a discarded block tail produces `found`, not `()`. The
/// help names every legal edit; returning the value is named only when the
/// enclosing function's return type is `found`, together with removing the
/// function's tail when that return would leave the tail unreachable under
/// the same M2 rule. Under M2 the help also names the explicit `discard`
/// statement (`discard expr;`), which consumes the value on purpose.
/// `discarded_value` when the enclosing return type is either a concrete
/// `HType` (`Some`) or symbolic (`None`, e.g. template return type `T` where a
/// concrete value is not known to satisfy `T`). When `None`, the help never
/// suggests `return it` from a concrete type.
/// E1112 for a discarded tail or implicit-discard expression statement whose
/// type involves the symbolic `T` parameter (`T` or `Option<T>`). Since `T: Copy`
/// can never substitute for `()`, a `T`-typed value is always non-unit in a
/// discarded position — so definition-site precheck rejects it with `E1112`
/// instead of skipping the check until instantiation. The message names the
/// real symbolic type (`T`, `Option<T>`) rather than a placeholder `Int`, and
/// the help never offers `print` (`Copy` alone does not guarantee printable)
/// and offers `return` only when the enclosing return type is that exact type.
pub(in crate::sema::check) fn discarded_symbolic_value(
    location: Location,
    type_label: &str,
    can_return: bool,
) -> Diagnostic {
    let help = if can_return {
        "bind the value with `let`, discard it with `discard expr;`, return it (removing the function's tail if that return would leave the tail unreachable), or remove the statement or tail expression."
    } else {
        "bind the value with `let`, discard it with `discard expr;`, or remove the statement or tail expression."
    };
    Diagnostic::new(
        codes::E1112,
        location,
        format!("value of type `{type_label}` is discarded here"),
        "the M2 edition does not allow a non-unit value to be discarded implicitly; an expression statement or a discarded block tail accepts only a unit value.",
        help,
    )
}

pub(in crate::sema::check) fn discarded_value_with_return_hint(
    location: Location,
    found: HType,
    return_type: Option<HType>,
) -> Diagnostic {
    let can_return = return_type == Some(found);
    // A record value cannot be passed to `print` (E1108), so its help never
    // offers printing it.
    let help = if matches!(found, HType::Record(_) | HType::Variant(_)) {
        if can_return {
            "bind the value with `let`, discard it with `discard expr;`, return it (removing the function's tail if that return would leave the tail unreachable), or remove the statement or tail expression."
        } else {
            "bind the value with `let`, discard it with `discard expr;`, or remove the statement or tail expression."
        }
    } else if can_return {
        "bind the value with `let`, print it with `print(...)`, discard it with `discard expr;`, return it (removing the function's tail if that return would leave the tail unreachable), or remove the statement or tail expression."
    } else {
        "bind the value with `let`, print it with `print(...)`, discard it with `discard expr;`, or remove the statement or tail expression."
    };
    Diagnostic::new(
        codes::E1112,
        location,
        format!("value of type `{}` is discarded here", found.name()),
        "the M2 edition does not allow a non-unit value to be discarded implicitly; an expression statement or a discarded block tail accepts only a unit value.",
        help,
    )
}

/// E1105 for a `discard` statement whose expression has type `()`
/// (RFC 0007 REQ-002): there is no value to consume, so the statement is
/// redundant or mistaken. The help removes `discard` so the expression runs
/// as a statement, or asks for a value expression; a parenthesised call also
/// drops its parentheses because a grouped call is not a statement (E0202).
pub(in crate::sema::check) fn discarded_unit_value(
    location: Location,
    parenthesised: bool,
) -> Diagnostic {
    let help = if parenthesised {
        "remove `discard` and the parentheses around the call and run it as a statement, or discard an expression that produces a value."
    } else {
        "remove `discard` and run the expression as a statement, or discard an expression that produces a value."
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so there is no value for `discard` to consume.",
        help,
    )
}

/// E1111 for a `discard` statement whose expression is a `print` call
/// (RFC 0007 REQ-002): a `print` writes a line and produces no value to
/// consume, so the help tells the reader to drop `discard` first and run the
/// `print` as a statement, rather than leaving a bare `print` inside the
/// discarded expression.
pub(in crate::sema::check) fn discarded_print_value(
    location: Location,
    parenthesised: bool,
) -> Diagnostic {
    let help = if parenthesised {
        "remove `discard` and the parentheses around the `print`, run the `print(...);` as a statement, then discard a value-producing expression or remove the `discard` statement."
    } else {
        "remove `discard` and run the `print(...);` as a statement, or discard an expression that produces a value."
    };
    Diagnostic::new(
        codes::E1111,
        location,
        "`print` cannot be used where a value is required",
        "`print` writes a line and produces no value, so there is no value for `discard` to consume.",
        help,
    )
}

/// The M2 diagnostic for an `if` used as a value without an `else` branch
/// (RFC 0007 REQ-001): the missing path produces no value while the position
/// requires one (of `expected` when the type is known).
pub(in crate::sema::check) fn missing_if_value(
    location: Location,
    expected: Option<HType>,
) -> Diagnostic {
    let (reason, help) = match expected {
        Some(ty) => (
            format!(
                "an `if` without `else` produces no value when every condition is `false`, and this position requires a value of type `{}`.",
                ty.name()
            ),
            format!(
                "add an `else` branch that produces a value of type `{}`.",
                ty.name()
            ),
        ),
        None => (
            "an `if` without `else` produces no value when every condition is `false`, and this position requires a value."
                .to_string(),
            "add an `else` branch that produces a value.".to_string(),
        ),
    };
    Diagnostic::new(
        codes::E1113,
        location,
        "`if` used as a value is missing an `else` branch",
        reason,
        help,
    )
}

/// The M2 diagnostic for a branch of an `if` used as a value that produces
/// no value (`()`): a completing branch without a tail expression, or a tail
/// that is a unit call. The branch cannot join a value-typed `if`.
pub(in crate::sema::check) fn branch_unit_value(
    location: Location,
    expected: Option<HType>,
) -> Diagnostic {
    let (reason, help) = match expected {
        Some(ty) => (
            format!(
                "the branch produces no value, so it cannot produce the `{}` this `if` expression requires.",
                ty.name()
            ),
            format!("give the branch a tail expression of type `{}`.", ty.name()),
        ),
        None => (
            "the branch produces no value, so it cannot be used where the `if` expression needs a value."
                .to_string(),
            "give the branch a tail expression that produces a value.".to_string(),
        ),
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        reason,
        help,
    )
}

/// The M2 diagnostic for a block used as a value that produces no value
/// (`()`): a completing block without a tail expression, or a tail that is a
/// unit expression. The block cannot satisfy a value position.
pub(in crate::sema::check) fn block_unit_value(
    location: Location,
    expected: Option<HType>,
) -> Diagnostic {
    let (reason, help) = match expected {
        Some(ty) => (
            format!(
                "the block produces no value, so it cannot produce the `{}` this position requires.",
                ty.name()
            ),
            format!(
                "make the block's tail produce a value of type `{}`.",
                ty.name()
            ),
        ),
        None => (
            "the block produces no value, so it cannot be used where a value is required."
                .to_string(),
            "make the block's tail produce a value.".to_string(),
        ),
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        reason,
        help,
    )
}

/// The M2 diagnostic for a branch of an `if` used as a value whose type
/// differs from the required branch type (RFC 0007 REQ-001). The location is
/// the branch tail expression, or the branch block's opening brace when the
/// branch has no tail. When the required type came from an earlier branch
/// rather than the surrounding position, the help also names changing the
/// other branches.
pub(in crate::sema::check) fn branch_type_mismatch(
    location: Location,
    expected: HType,
    found: HType,
    change_others: bool,
) -> Diagnostic {
    let help = if change_others {
        format!(
            "change this branch to produce `{}`, or change the other branches to produce `{}`.",
            expected.name(),
            found.name()
        )
    } else {
        format!("change this branch to produce `{}`.", expected.name())
    };
    Diagnostic::new(
        codes::E1114,
        location,
        format!(
            "`if` branch has type `{}`, expected `{}`",
            found.name(),
            expected.name()
        ),
        format!(
            "every value-producing branch of an `if` used as a value must produce the same type; this branch produces `{}` while `{}` is required.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

pub(in crate::sema::check) fn assign_to_immutable(
    location: &Location,
    name: &str,
    parameter: bool,
) -> Diagnostic {
    let help = if parameter {
        // A parameter list cannot carry `mut`, so the edit shadows the
        // parameter with a mutable local. The shadowing `let` goes at the
        // start of the function body, not immediately before the
        // assignment: inside a loop a per-iteration binding would reset
        // every pass and the loop would never finish.
        format!(
            "declare a mutable local that shadows the parameter with `let mut {name} = {name};` at the start of the function body if it must change."
        )
    } else {
        format!("declare the binding as `let mut {name} = ...;` if it must change.")
    };
    Diagnostic::new(
        codes::E1106,
        *location,
        format!("cannot assign to immutable variable `{name}`"),
        "the binding was declared without `mut`, and parameters are always immutable.",
        help,
    )
}

/// The M2 diagnostic for an assignment to a parameter (RFC 0007 REQ-005):
/// the parameter itself can never be assigned, and a `let` that shadows it
/// is `E1009`, so the edit declares an independent mutable local with a
/// fresh name `local` at the start of the function body and assigns to that
/// local instead. The name is chosen by the checker not to collide with any
/// name in the function, so following the help does not produce another
/// error (REQ-072).
pub(in crate::sema::check) fn assign_to_parameter_with_local(
    location: &Location,
    name: &str,
    local: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1106,
        *location,
        format!("cannot assign to immutable variable `{name}`"),
        format!(
            "a parameter is immutable, and the M2 edition does not allow a `let` to shadow a parameter with `let mut {name} = {name};`."
        ),
        format!(
            "declare a mutable local with a new name, `let mut {local} = {name};`, at the start of the function body, assign to `{local}` instead of `{name}`, and read `{local}` where the updated value is needed."
        ),
    )
}

pub(in crate::sema::check) fn bare_return_in_value_function(
    location: &Location,
    return_type: HType,
    body: BodySummary,
) -> Diagnostic {
    bare_return_with_label(
        location,
        return_type.name(),
        sample_value(return_type),
        body,
    )
}

pub(in crate::sema::check) fn bare_return_with_label(
    location: &Location,
    return_type_name: &str,
    return_sample: &str,
    body: BodySummary,
) -> Diagnostic {
    // Removing the return type is a local edit only when no reachable tail,
    // other value return or recursive use would break in a unit function.
    // The caller's summary already gathered every fact in one walk.
    let completes = body.completes;
    let tail_is_reachable = body.has_tail && completes;
    let other_value_returns = body.value_returns > 0;
    let recursive = body.recursive;
    let help = if tail_is_reachable || other_value_returns {
        if completes && !tail_is_reachable {
            // Fixing this bare return alone leaves the body able to reach its
            // closing brace without a value, so the tail step is named too.
            format!(
                "return a value of type `{}`, as in `return {};`, and add a tail value of type `{}` before the closing brace on the completing path.",
                return_type_name, return_sample, return_type_name
            )
        } else {
            format!(
                "return a value of type `{}`, as in `return {};`.",
                return_type_name, return_sample
            )
        }
    } else if recursive && completes {
        format!(
            "return a value of type `{}`, as in `return {};`, add a tail value of type `{}` before the closing brace on the completing path, and keep the return type because the recursive call in this function needs it.",
            return_type_name, return_sample, return_type_name
        )
    } else if recursive {
        format!(
            "return a value of type `{}`, as in `return {};`; the recursive call in this function needs that result type.",
            return_type_name, return_sample
        )
    } else if completes {
        "return a value on every completing path, or remove the return type so the function returns nothing and write `return;` without a value."
            .to_string()
    } else {
        "return a value, as in `return value;`, or remove the return type so the function returns nothing and write `return;` without a value."
            .to_string()
    };
    Diagnostic::new(
        codes::E1107,
        *location,
        format!(
            "`return` without a value in a function returning `{}`",
            return_type_name
        ),
        "a function that declares a return type must return a value of that type.",
        help,
    )
}

pub(in crate::sema::check) fn loop_control_outside_loop(
    location: &Location,
    keyword: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1110,
        *location,
        format!("`{keyword}` outside a loop"),
        format!(
            "`{keyword}` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop."
        ),
        format!("remove the `{keyword}` statement, or move it inside a loop."),
    )
}
