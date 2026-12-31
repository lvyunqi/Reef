//! Diagnostics for a declared function name used where a value is expected
//! (or assigned to), including operator-operand cut sub-steps.

use super::*;

/// The help for a function name used as an operand of `==` or `!=`: the
/// sibling's type decides the fix, and a unit function is moved to a
/// statement. Returns the help and both structured facts.
fn function_value_operand_same(
    name: &str,
    function_type: HType,
    other: Option<HType>,
) -> (String, bool, bool) {
    match other {
        Some(HType::Unit) => {
            // The other operand is unit: both sides need a real value
            // type, because matching `()` would only produce E1104
            // A function name here must become a value or
            // a call too.
            if function_type == HType::Unit {
                (
                    format!(
                        "call the function as a statement `{name}(...);` and replace the `()` operand with a value of type `Int` or `Bool`, then compare two values of the same type, because neither `()` operand can be compared."
                    ),
                    false,
                    false,
                )
            } else {
                (
                    format!(
                        "call `{name}(...)` to produce {} value and replace the `()` operand with {}, because unit cannot be an operand of `==` or `!=`.",
                        type_article(function_type),
                        operand_article(function_type)
                    ),
                    false,
                    false,
                )
            }
        }
        Some(ty) => {
            if function_type == ty {
                (
                    format!(
                        "call the function as `{name}(...)` to produce {} operand.",
                        type_article(ty)
                    ),
                    false,
                    false,
                )
            } else if function_type == HType::Unit {
                (
                    format!(
                        "call the function as a statement `{name}(...);` and replace this operand with {}, because the function returns no value and cannot be an operand of `==` or `!=`.",
                        operand_article(ty)
                    ),
                    false,
                    true,
                )
            } else {
                (
                    format!(
                        "call `{name}(...)` to produce {}, then change the `{}` operand to {} so both operands of `==` or `!=` have the same type, or replace this operand with {}.",
                        type_article(function_type),
                        ty.name(),
                        operand_article(function_type),
                        operand_article(ty)
                    ),
                    true,
                    false,
                )
            }
        }
        None => {
            // Left side of `==` / `!=`: the other operand's type is not
            // known yet, so the help names an edit that does check: call
            // the function and make the other operand its type, or
            // replace the name with a value of the other operand's type.
            // A unit function can never be an operand.
            if function_type == HType::Unit {
                (
                    format!(
                        "call the function as a statement `{name}(...);`, compare the other operand with a value of the same type (replace it with an `Int` or `Bool` expression if it is not a value), because the function returns no value and neither side may be `()`."
                    ),
                    true,
                    true,
                )
            } else {
                (
                    format!(
                        "call the function as `{name}(...)` and compare it with {} operand, replacing the other operand if it has another type, because both operands of `==` and `!=` must have the same type, either `Int` or `Bool`.",
                        type_article(function_type)
                    ),
                    true,
                    false,
                )
            }
        }
    }
}

/// The help for a function name used where an expression of type
/// `expected` is required (an annotated initializer, expected position or
/// condition slot). Returns the help and the two structured facts.
fn function_value_expected(
    name: &str,
    function_type: HType,
    expected: HType,
) -> (String, bool, bool) {
    if expected == HType::Unit {
        if function_type == HType::Unit {
            (
                format!("call the function as `{name}(...)` to run it, or remove the expression."),
                false,
                false,
            )
        } else {
            (
                format!(
                    "call the function as `print({name}(...))` to show its `{}` result, or remove the expression.",
                    function_type.name()
                ),
                false,
                false,
            )
        }
    } else if function_type == expected {
        (
            format!(
                "call the function as `{name}(...)` to produce `{}`.",
                expected.name()
            ),
            false,
            false,
        )
    } else if function_type == HType::Unit {
        (
            format!(
                "call the function as a statement `{name}(...);`; it returns no value and cannot produce `{}`.",
                expected.name()
            ),
            false,
            true,
        )
    } else {
        (
            format!(
                "call the function as `{name}(...)` in an expression of type `{}`; its result is `{}`.",
                expected.name(),
                function_type.name()
            ),
            false,
            false,
        )
    }
}

/// The help for a function name used where a condition must be `Bool`.
fn function_value_condition(name: &str, function_type: HType) -> (String, bool, bool) {
    match function_type {
        HType::Bool => (
            format!("call the function as `{name}(...)` to use its `Bool` result."),
            false,
            false,
        ),
        HType::Int => (
            format!(
                "call the function as `{name}(...)` and compare the result, as in `{name}(...) > 0`."
            ),
            false,
            false,
        ),
        HType::Unit => (
            format!(
                "call the function as a statement `{name}(...);` before the condition, then write a `Bool` condition such as `true`; it returns no value."
            ),
            false,
            true,
        ),
        HType::Record(record) => (
            format!(
                "call the function as `{name}(...)`, then compare a field of its `{}` result to get a `Bool`, or write a `Bool` condition such as `0 < 1`.",
                record.name
            ),
            false,
            false,
        ),
        HType::Variant(variant) => (
            format!(
                "match the `{}` result of `{name}(...)` to get a `Bool` (or call a field of a payload), or write a `Bool` condition such as `0 < 1`.",
                variant.name
            ),
            false,
            false,
        ),
    }
}

/// The help for a function name used as the value of `return`.
fn function_value_return(
    name: &str,
    function_type: HType,
    enclosing_return: HType,
) -> (String, bool, bool) {
    if enclosing_return == HType::Unit {
        (
            format!(
                "write `return;` without a value, or call the function as a statement `{name}(...);` before returning."
            ),
            false,
            false,
        )
    } else if function_type == enclosing_return {
        (
            format!(
                "call the function as `{name}(...)` to return its `{}` value.",
                function_type.name()
            ),
            false,
            false,
        )
    } else if function_type == HType::Unit {
        (
            format!(
                "call the function as a statement `{name}(...);` before returning a value of type `{}`; it returns no value.",
                enclosing_return.name()
            ),
            false,
            true,
        )
    } else {
        (
            format!(
                "call the function as `{name}(...)` where its `{}` result is used, or return a value of type `{}`.",
                function_type.name(),
                enclosing_return.name()
            ),
            false,
            false,
        )
    }
}

/// The help for a function name used as an operator operand.
fn function_value_operand(name: &str, function_type: HType, wanted: HType) -> (String, bool, bool) {
    if function_type == wanted {
        (
            format!(
                "call the function as `{name}(...)` to produce the `{}` operand.",
                wanted.name()
            ),
            false,
            false,
        )
    } else if function_type == HType::Unit {
        (
            format!(
                "call the function as a statement `{name}(...);`; it returns no value and cannot supply {} operand.",
                type_article(wanted)
            ),
            false,
            true,
        )
    } else {
        (
            format!(
                "the operator needs an operand of type `{}` and `{name}(...)` returns `{}`, so use an expression of type `{}` instead.",
                wanted.name(),
                function_type.name(),
                wanted.name()
            ),
            false,
            false,
        )
    }
}

/// The help for a function name used in an unconstrained value position.
fn function_value_value(name: &str, function_type: HType) -> (String, bool, bool) {
    if function_type == HType::Unit {
        (
            format!("call the function as a statement `{name}(...);`; it returns no value."),
            false,
            true,
        )
    } else {
        (
            format!(
                "call the function as `{name}(...)` to use its `{}` result.",
                function_type.name()
            ),
            false,
            false,
        )
    }
}

/// The help for a function name used to initialize a `let` binding.
fn function_value_init(name: &str, function_type: HType) -> (String, bool, bool) {
    if function_type == HType::Unit {
        (
            format!(
                "call the function as a statement `{name}(...);`, then initialize the variable with a value such as `0`; it returns no value."
            ),
            false,
            true,
        )
    } else {
        (
            format!(
                "call the function as `{name}(...)` to initialize the variable with its `{}` result.",
                function_type.name()
            ),
            false,
            false,
        )
    }
}

/// The help for a function name used as a function tail expression: the
/// declared return type and the function result decide whether the call
/// moves to a statement, is compared, or supplies the tail value. Returns
/// the help and the two structured facts.
fn function_value_tail(name: &str, function_type: HType, expected: HType) -> (String, bool, bool) {
    if function_type == HType::Unit {
        (
            format!(
                "call the function `{name}(...);` as a statement first and then give the function a tail value of type `{}` or an explicit `return`, because it returns no value.",
                expected.name()
            ),
            false,
            true,
        )
    } else if expected == HType::Unit {
        (
            format!(
                "call the function as `{name}(...)`; its `{}` result cannot be a unit tail, so print it in a statement instead.",
                function_type.name()
            ),
            false,
            false,
        )
    } else if function_type == expected {
        (
            format!(
                "call the function as `{name}(...)` to produce the `{}` tail value.",
                expected.name()
            ),
            false,
            false,
        )
    } else {
        (
            format!(
                "call the function as `{name}(...)` in a statement, and give the function {} tail value, because its result `{}` does not match the declared return type.",
                type_article(expected),
                function_type.name()
            ),
            false,
            false,
        )
    }
}

pub(in super::super) fn function_used_as_value(
    location: &Location,
    name: &str,
    function_type: HType,
    context: Context,
) -> Diagnostic {
    let reason = "a function name may appear only as the callee of a call, and Reef has no first-class functions.";
    // Each arm decides from its own branch whether the help names calling
    // the function as a statement because it returns no value (`unit_return`)
    // and whether it names replacing the other operand or both operands of
    // an enclosing comparison (`names_sibling`). Later help steps read these
    // facts instead of the sentence.
    let (help, names_sibling, unit_return) = match context {
        Context::Discarded => (
            format!(
                "call the function as `{name}(...)`, or use a variable of type `Int` or `Bool` here."
            ),
            false,
            false,
        ),
        Context::Condition => function_value_condition(name, function_type),
        Context::Return(needed) => function_value_return(name, function_type, needed),
        Context::ExpectedInit(expected) => {
            return function_used_as_value_init(location, name, function_type, expected);
        }
        Context::Expected(expected) => function_value_expected(name, function_type, expected),
        Context::Operand(wanted) => function_value_operand(name, function_type, wanted),
        Context::OperandSame(other, _) => function_value_operand_same(name, function_type, other),
        Context::Tail(expected) => function_value_tail(name, function_type, expected),
        Context::Value => function_value_value(name, function_type),
        Context::Init => function_value_init(name, function_type),
        Context::OperandCut { .. } => function_value_operand_cut(name, function_type, context),
        Context::ConsumeResult | Context::PropagateResult => (
            format!("call `{name}(...)` to obtain a `Result` value here."),
            false,
            false,
        ),
        Context::SymbolicParam(_) => (
            format!(
                "call the function as `{name}(...)` to produce the value required by the surrounding type parameter position."
            ),
            false,
            false,
        ),
    };
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be used as a value"),
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
    .with_unit_function(unit_return)
}

/// The help for a unit or value function name used in the operand of an
/// operator whose own result cannot satisfy the surrounding position:
/// the operand or sibling fix, the moved call, and the outer position
/// step. Returns the help, whether it already names replacing the sibling
/// operand, and whether the function returns no value.
fn function_value_operand_cut(
    name: &str,
    function_type: HType,
    context: Context,
) -> (String, bool, bool) {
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
        return (String::new(), false, false);
    };
    let step = outer_need_step(kind, needed, result, source, produces);
    let repaired = if own == HType::Unit { result } else { own };
    if let Some(wanted) = wanted
        && function_type == wanted
    {
        return function_value_wanted_match(name, wanted, peer, peer_wrapped, step.clause());
    }
    if function_type == HType::Unit {
        return function_value_unit_cut(
            name,
            wanted,
            peer,
            peer_wrapped,
            needed,
            repaired,
            step.clause(),
        );
    }
    if let Some(wanted) = wanted {
        return function_value_wanted_other(name, function_type, wanted, step.clause());
    }
    function_value_same_operand_cut(name, function_type, peer, step.clause())
}

/// The cut help when the function's own result type matches the operator's
/// required operand type.
fn function_value_wanted_match(
    name: &str,
    wanted: HType,
    peer: Option<HType>,
    peer_wrapped: bool,
    step: &str,
) -> (String, bool, bool) {
    if peer == Some(HType::Unit) {
        let unwrap = if peer_wrapped {
            "remove the parentheses around the `()` operand, "
        } else {
            ""
        };
        (
            and_step(
                &format!(
                    "call the function as `{name}(...)` to produce the `{}` operand, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    wanted.name(),
                    operand_article(wanted)
                ),
                step,
            ),
            true,
            false,
        )
    } else {
        (
            and_step(
                &format!(
                    "call the function as `{name}(...)` to produce the `{}` operand",
                    wanted.name()
                ),
                step,
            ),
            false,
            false,
        )
    }
}

/// The cut help for a function that returns no value, in any operand slot.
fn function_value_unit_cut(
    name: &str,
    wanted: Option<HType>,
    peer: Option<HType>,
    peer_wrapped: bool,
    needed: HType,
    repaired: HType,
    step: &str,
) -> (String, bool, bool) {
    if peer == Some(HType::Unit) {
        let unwrap = if peer_wrapped {
            "remove the parentheses around the `()` operand, "
        } else {
            ""
        };
        (
            and_step(
                &format!(
                    "call the function as a statement `{name}(...);`; it returns no value; {unwrap}call the `()` operand as a statement too and replace both operands with values of the same type"
                ),
                step,
            ),
            true,
            true,
        )
    } else if wanted.is_none() && peer.is_none() && needed == HType::Unit {
        (
            format!(
                "call the function as a statement `{name}(...);`; it returns no value, then print the other operand in a statement, because the block's value must be `()`."
            ),
            true,
            true,
        )
    } else if peer.is_some() {
        (
            and_step(
                &format!(
                    "call the function as a statement `{name}(...);`, replace this operand with {} so both operands of `==` or `!=` have the same type",
                    operand_article(repaired)
                ),
                step,
            ),
            true,
            false,
        )
    } else {
        (
            and_step(
                &format!("call the function as a statement `{name}(...);`; it returns no value"),
                step,
            ),
            false,
            true,
        )
    }
}

/// The cut help when the operator's required operand type differs from the
/// function's own result type.
fn function_value_wanted_other(
    name: &str,
    function_type: HType,
    wanted: HType,
    step: &str,
) -> (String, bool, bool) {
    (
        and_step(
            &format!(
                "the operator needs an operand of type `{}` and `{name}(...)` returns `{}`, so use an expression of type `{}` instead",
                wanted.name(),
                function_type.name(),
                wanted.name()
            ),
            step,
        ),
        false,
        false,
    )
}

/// The cut help for an equality operand with no required operand type of
/// its own: the sibling's type decides the replacement.
fn function_value_same_operand_cut(
    name: &str,
    function_type: HType,
    peer: Option<HType>,
    step: &str,
) -> (String, bool, bool) {
    match peer {
        Some(HType::Unit) => (
            and_step(
                &format!(
                    "call the function as `{name}(...)` to produce {}, then call the `()` operand as a statement and replace the `()` operand with a value of the same type, namely {}",
                    type_article(function_type),
                    operand_article(function_type)
                ),
                step,
            ),
            false,
            false,
        ),
        Some(ty) if ty != function_type => (
            and_step(
                &format!(
                    "call the function as `{name}(...)` to use its `{}` result, and change the `{}` operand to `{}` so both operands of `==` or `!=` have the same type",
                    function_type.name(),
                    ty.name(),
                    function_type.name()
                ),
                step,
            ),
            true,
            false,
        ),
        _ => (
            and_step(
                &format!(
                    "call the function as `{name}(...)` to use its `{}` result",
                    function_type.name()
                ),
                step,
            ),
            false,
            false,
        ),
    }
}

/// E1008 in an annotated `let` initializer: the binding needs a value of
/// the annotated type, so moving a unit call to a statement must also give
/// the variable a value.
fn function_used_as_value_init(
    location: &Location,
    name: &str,
    function_type: HType,
    expected: HType,
) -> Diagnostic {
    let reason = "a function name may appear only as the callee of a call, and Reef has no first-class functions.";
    let help = if function_type == expected {
        format!(
            "call the function as `{name}(...)` to initialize the variable with its `{}` result.",
            function_type.name()
        )
    } else if function_type == HType::Unit {
        format!(
            "call the function as a statement `{name}(...);`, then initialize the variable with a value of type `{}` such as `{}`; it returns no value.",
            expected.name(),
            sample_value(expected)
        )
    } else {
        format!(
            "call the function as `{name}(...)` in a statement, then initialize the variable with a value of type `{}`, because its result is `{}`.",
            expected.name(),
            function_type.name()
        )
    };
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be used as a value"),
        reason,
        help,
    )
    .with_unit_function(function_type == HType::Unit && function_type != expected)
}

/// E1008 for a generic function/template name used as a value when its
/// declared return type depends on its type parameter (`-> T`): never claim
/// the function returns no value (`()`) or substitute `Int`.
pub(in crate::sema::check) fn function_used_as_symbolic_return(
    location: &Location,
    name: &str,
    context: Context,
    parenthesised: bool,
) -> Diagnostic {
    let reason = "a function name may appear only as the callee of a call, and Reef has no first-class functions.";
    let base = match context {
        Context::Discarded => format!(
            "call the function as `{name}(...)` (and consume its result with `discard {name}(...);` if non-unit under M2), or use a variable here."
        ),
        _ => format!(
            "call the function as `{name}(...)` to produce its result for the surrounding position."
        ),
    };
    let help = if parenthesised {
        format!(
            "remove the parentheses around `{name}` and {}",
            lower_first(&base)
        )
    } else {
        base
    };
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be used as a value"),
        reason,
        help,
    )
}

/// E1008 at the left side of an assignment statement. Calling the function,
/// the value-position help, cannot make `f() = 1;` valid, so this help
/// points at a mutable variable instead.
pub(in super::super) fn function_as_assignment_target(
    location: &Location,
    name: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be assigned to"),
        "a function name may appear only as the callee of a call, and the target of an assignment must be a mutable variable.",
        format!(
            "assign to a mutable variable instead, or call the function as `{name}(...)` without assigning to it."
        ),
    )
}
