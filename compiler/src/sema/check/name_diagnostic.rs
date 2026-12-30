//! Name and call diagnostics for the semantic checker.
//!
//! The builders here explain undefined names, functions used as values,
//! variables called as functions, unknown callees and wrong argument
//! counts, including the extra edit the surrounding position may still
//! need.

use super::*;

/// The fields of a `Context::OperandCut` the undefined-name help reads.
struct UndefinedOperandCut<'a> {
    name: &'a str,
    wanted: Option<HType>,
    peer: Option<HType>,
    result: HType,
    own: HType,
    needed: HType,
    kind: NeedKind,
    source: &'a str,
    produces: &'a str,
}

/// The help for an undefined name inside an operator whose own result cannot
/// satisfy the surrounding position: the declaration (typed by the operand
/// when it is known) plus the enclosing position's step and any unit-sibling
/// replacement. Returns the help and whether it names replacing the sibling
/// operand.
fn undefined_variable_operand_cut(cut: UndefinedOperandCut<'_>) -> (String, bool) {
    let UndefinedOperandCut {
        name,
        wanted,
        peer,
        result,
        own,
        needed,
        kind,
        source,
        produces,
    } = cut;
    let mut names_sibling = false;
    let declared = match wanted {
        Some(ty) => format!(
            "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling",
            ty.name()
        ),
        None if peer == Some(HType::Unit) => format!(
            "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, and replace the `()` operand with a value of the same type"
        ),
        // The sibling's type is known: only a declaration of that type makes
        // the comparison check.
        None if let Some(ty) = peer => format!(
            "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling",
            ty.name()
        ),
        None => format!(
            "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, so both operands of `==` or `!=` have the same type"
        ),
    };
    let step = outer_need_step(kind, needed, result, source, produces).and_clause();
    // The unit sibling is replaced with the type the repaired inner expression
    // has, not the enclosing operator's own result: `g() == (missing + 2)`
    // needs an `Int` sibling while `g() == (missing < 2)` needs a `Bool` one.
    let replacement = if own == HType::Unit { result } else { own };
    if wanted.is_none() && peer.is_none() {
        names_sibling = true;
    }
    let peer_clause = match (peer, wanted) {
        (Some(HType::Unit), Some(_)) if replacement != HType::Unit => {
            names_sibling = true;
            format!(
                " and replace the `()` operand with {} so both operands of `==` or `!=` have the same type",
                operand_article(replacement)
            )
        }
        _ => String::new(),
    };
    (
        join_step(&format!("{declared}{peer_clause}"), &step),
        names_sibling,
    )
}

pub(super) fn undefined_variable(location: &Location, name: &str, context: Context) -> Diagnostic {
    let reason =
        "no visible `let` binding or parameter has this name at this point in the program.";
    let unit_return = context == Context::Return(HType::Unit);
    let mut names_sibling = false;
    let help = if unit_return {
        format!(
            "the function returns no value, so write `return;` without an operand; to show `{name}`, declare `let {name} = ...;` and print it in a statement before returning."
        )
    } else {
        match context {
            Context::Expected(HType::Unit) => format!(
                "the block's value must be `()`; remove this expression, or declare `{name}` with `let {name} = ...;` and print it instead."
            ),
            Context::Expected(expected)
            | Context::ExpectedInit(expected)
            | Context::Operand(expected) => format!(
                "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling.",
                expected.name()
            ),
            Context::Tail(expected) => format!(
                "declare the variable with `let {name}: {} = ...;` before this tail, or give the function {} tail value.",
                expected.name(),
                type_article(expected)
            ),
            Context::OperandSame(Some(HType::Unit), _) => format!(
                "declare the variable with `let {name}: Int = ...;` before this use, or fix the spelling, and replace the `()` operand with a value of the same type."
            ),
            Context::OperandSame(Some(ty), _) => format!(
                "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling.",
                ty.name()
            ),
            Context::OperandSame(None, _) => {
                names_sibling = true;
                format!(
                    "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, so both operands of `==` or `!=` have the same type."
                )
            }
            Context::Condition => format!(
                "declare the variable with `let {name}: Bool = ...;` before this use, or write a comparison such as `0 < 1`."
            ),
            Context::Return(needed) => format!(
                "declare the variable with `let {name}: {} = ...;` before this return, or fix the spelling.",
                needed.name()
            ),
            Context::OperandCut {
                wanted,
                peer,
                result,
                own,
                needed,
                kind,
                source,
                produces,
                ..
            } => {
                let (help, sibling) = undefined_variable_operand_cut(UndefinedOperandCut {
                    name,
                    wanted,
                    peer,
                    result,
                    own,
                    needed,
                    kind,
                    source,
                    produces,
                });
                names_sibling = sibling;
                help
            }
            _ => format!(
                "declare the variable with `let {name} = ...;` before this use, or fix the spelling."
            ),
        }
    };
    Diagnostic::new(
        codes::E1001,
        *location,
        format!("undefined variable `{name}`"),
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// E1001 at the target of an assignment statement. The generic help suggests
/// adding an immutable `let`, which would still fail with E1106 on the
/// assignment that remains, so this help names `let mut` as well.
pub(super) fn undefined_assignment_target(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1001,
        *location,
        format!("undefined variable `{name}`"),
        "no visible `let` binding or parameter has this name at this point in the program.",
        format!(
            "declare `{name}` first with `let mut {name} = ...;` if it changes, or write `let {name} = ...;` here to bind it once."
        ),
    )
}

/// Returns the type a call to `function` produces.
pub(super) fn function_return_type(function: &ast::Function, records: &RecordTable) -> HType {
    match function.return_type {
        Some(ty) => ast_type(ty, records),
        None => HType::Unit,
    }
}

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

pub(super) fn function_used_as_value(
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
    let step = outer_need_step(kind, needed, result, source, produces).and_clause();
    let repaired = if own == HType::Unit { result } else { own };
    if let Some(wanted) = wanted
        && function_type == wanted
    {
        return function_value_wanted_match(name, wanted, peer, peer_wrapped, &step);
    }
    if function_type == HType::Unit {
        return function_value_unit_cut(name, wanted, peer, peer_wrapped, needed, repaired, &step);
    }
    if let Some(wanted) = wanted {
        return function_value_wanted_other(name, function_type, wanted, &step);
    }
    function_value_same_operand_cut(name, function_type, peer, &step)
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
            join_step(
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
            join_step(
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
            join_step(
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
            join_step(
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
            join_step(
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
        join_step(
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
            join_step(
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
            join_step(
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
            join_step(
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

/// E1008 at the left side of an assignment statement. Calling the function,
/// the value-position help, cannot make `f() = 1;` valid, so this help
/// points at a mutable variable instead.
pub(super) fn function_as_assignment_target(location: &Location, name: &str) -> Diagnostic {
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

/// The help for a variable name called as a function in the operand of an
/// operator whose own result cannot satisfy the surrounding position: the
/// argument-list removal, operand or sibling edit, and the outer position
/// step. Returns the help and whether it already names the sibling operand.
fn variable_called_operand_cut(
    name: &str,
    variable_type: HType,
    context: Context,
) -> (String, bool) {
    let Context::OperandCut {
        wanted,
        peer,
        peer_wrapped,
        result,
        own: _,
        needed,
        kind,
        source,
        produces,
    } = context
    else {
        return (String::new(), false);
    };
    let mut names_sibling = false;
    let step = outer_need_step(kind, needed, result, source, produces).and_clause();
    let help = match wanted {
        Some(wanted) if variable_type == wanted && peer == Some(HType::Unit) => {
            let unwrap = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            names_sibling = true;
            join_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value as the operand, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    wanted.name(),
                    operand_article(wanted)
                ),
                &step,
            )
        }
        Some(wanted) if variable_type == wanted => join_step(
            &format!(
                "remove the argument list after `{name}` to use its `{}` value as the operand",
                wanted.name()
            ),
            &step,
        ),
        Some(wanted) => join_step(
            &format!(
                "the operator needs an operand of type `{}` and `{name}` has type `{}`, so use an expression of type `{}` instead",
                wanted.name(),
                variable_type.name(),
                wanted.name()
            ),
            &step,
        ),
        None if peer == Some(HType::Unit) => {
            names_sibling = true;
            join_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value, call the `()` operand as a statement, and replace the `()` operand with a value of the same type, namely {}, so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    operand_article(variable_type)
                ),
                &step,
            )
        }
        None if matches!(peer, Some(ty) if ty == variable_type) => join_step(
            &format!(
                "remove the argument list after `{name}` to use its `{}` value",
                variable_type.name()
            ),
            &step,
        ),
        None if let Some(ty) = peer => {
            names_sibling = true;
            join_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value, and change the `{}` operand to `{}` so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    ty.name(),
                    variable_type.name()
                ),
                &step,
            )
        }
        None => join_step(
            &format!(
                "remove the argument list after `{name}`, or rename the call to the function you meant"
            ),
            &step,
        ),
    };
    (help, names_sibling)
}

/// E1007: a variable name used as the callee of a call, with the help for
/// the surrounding position and whether it already names replacing the other
/// operand of an enclosing comparison.
pub(super) fn variable_called_as_function(
    location: &Location,
    name: &str,
    variable_type: HType,
    context: Context,
) -> Diagnostic {
    let reason = "a variable holds a value of type `Int` or `Bool`, and only declared functions can be called.";
    // Set by an arm whose help names replacing the other operand or both
    // operands of an enclosing comparison; later steps read the fact.
    let mut names_sibling = false;
    let help = match context {
        Context::ExpectedInit(expected) => {
            return variable_called_as_function_init(location, name, variable_type, expected);
        }
        Context::Discarded => {
            "remove this expression, or call a declared function instead; a variable cannot be called."
                .to_string()
        }
        Context::Value | Context::Init => format!(
            "remove the argument list after `{name}`, or rename the call to the function you meant."
        ),
        Context::Condition => variable_called_condition(name, variable_type),
        Context::Return(needed) => variable_called_return(name, variable_type, needed),
        Context::Expected(expected) => variable_called_expected(name, variable_type, expected),
        Context::Operand(wanted) => variable_called_operand(name, variable_type, wanted),
        Context::OperandSame(other, _) => {
            let (help, sibling) = variable_called_operand_same(name, variable_type, other);
            names_sibling = sibling;
            help
        }
        Context::Tail(expected) => variable_called_tail(name, variable_type, expected),
        Context::OperandCut { .. } => {
            let (help, sibling) = variable_called_operand_cut(name, variable_type, context);
            names_sibling = sibling;
            help
        }
        Context::ConsumeResult | Context::PropagateResult => format!(
            "remove the argument list after `{name}`, or call a function returning `Result` here instead."
        ),
    };
    Diagnostic::new(
        codes::E1007,
        *location,
        format!("variable `{name}` cannot be called"),
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// The E1007 help in a condition: a `Bool` variable is tested directly and an
/// `Int` variable needs a comparison.
fn variable_called_condition(name: &str, variable_type: HType) -> String {
    if variable_type == HType::Bool {
        format!(
            "remove the argument list after `{name}` to test `{name}` directly, or rename the call to the function you meant."
        )
    } else {
        format!(
            "remove the argument list after `{name}` and compare it, as in `{name} != 0`, or call a declared function instead."
        )
    }
}

/// The E1007 help in a `return` value position.
fn variable_called_return(name: &str, variable_type: HType, enclosing_return: HType) -> String {
    if enclosing_return == HType::Unit {
        format!(
            "write `return;` without a value, or print `{name}` before returning; a variable cannot be called."
        )
    } else if variable_type == enclosing_return {
        format!(
            "remove the argument list after `{name}` to return its value, or rename the call to the function you meant."
        )
    } else {
        format!(
            "return an expression of type `{}`; `{name}` has type `{}`.",
            enclosing_return.name(),
            variable_type.name()
        )
    }
}

/// The E1007 help in an expression checked against an explicit expected type.
fn variable_called_expected(name: &str, variable_type: HType, expected: HType) -> String {
    if expected == HType::Unit {
        format!(
            "write `print({name})` to show its value, or remove the expression; a variable cannot be called."
        )
    } else if variable_type == expected {
        format!(
            "remove the argument list after `{name}`, or rename the call to the function you meant."
        )
    } else {
        format!(
            "use an expression of type `{}`; `{name}` has type `{}`.",
            expected.name(),
            variable_type.name()
        )
    }
}

/// The E1007 help as an operand of an operator that requires `wanted`.
fn variable_called_operand(name: &str, variable_type: HType, wanted: HType) -> String {
    if variable_type == wanted {
        format!(
            "remove the argument list after `{name}` to use its `{}` value as the operand.",
            wanted.name()
        )
    } else {
        format!(
            "the operator needs an operand of type `{}` and `{name}` has type `{}`, so use an expression of type `{}` instead.",
            wanted.name(),
            variable_type.name(),
            wanted.name()
        )
    }
}

/// The E1007 help as an operand of `==` or `!=`, with whether it names
/// replacing the other operand.
fn variable_called_operand_same(
    name: &str,
    variable_type: HType,
    other: Option<HType>,
) -> (String, bool) {
    match other {
        Some(HType::Unit) => (
            format!(
                "remove the argument list after `{name}` to use its `{}` value, and replace the `()` operand with {}; unit can never be an operand of `==` or `!=`.",
                variable_type.name(),
                operand_article(variable_type)
            ),
            false,
        ),
        Some(ty) => {
            if variable_type == ty {
                (
                    format!(
                        "remove the argument list after `{name}` to compare its `{}` value.",
                        ty.name()
                    ),
                    false,
                )
            } else {
                (
                    format!(
                        "both operands must have the same type, but `{name}` has type `{}` while the other operand is `{}`; remove the argument list after `{name}` and change the other operand to `{}`, or use a variable of type `{}` here.",
                        variable_type.name(),
                        ty.name(),
                        variable_type.name(),
                        ty.name()
                    ),
                    true,
                )
            }
        }
        None => (
            format!(
                "remove the argument list after `{name}` to use its `{}` value, and compare it with an operand of the same type, replacing the other operand if it has another type; both operands of `==` and `!=` must have the same type, either `Int` or `Bool`.",
                variable_type.name()
            ),
            true,
        ),
    }
}

/// The E1007 help as a function's tail value.
fn variable_called_tail(name: &str, variable_type: HType, expected: HType) -> String {
    if variable_type == expected {
        format!(
            "remove the argument list after `{name}` to produce the `{}` tail value.",
            expected.name()
        )
    } else {
        format!(
            "this function returns `{}`, `{name}` has type `{}`, so give the function {} tail value or call a declared function that returns it.",
            expected.name(),
            variable_type.name(),
            type_article(expected)
        )
    }
}

/// E1007 in an annotated `let` initializer: removing the argument list
/// must produce the annotated type and keep the binding.
fn variable_called_as_function_init(
    location: &Location,
    name: &str,
    variable_type: HType,
    expected: HType,
) -> Diagnostic {
    let reason = "a variable holds a value of type `Int` or `Bool`, and only declared functions can be called.";
    let help = if variable_type == expected {
        format!(
            "remove the argument list after `{name}` to initialize the variable with its `{}` value, or rename the call to the function you meant.",
            expected.name()
        )
    } else {
        format!(
            "remove the argument list after `{name}` and initialize the variable with a value of type `{}`, because `{name}` has type `{}`, or rename the call to the function you meant.",
            expected.name(),
            variable_type.name()
        )
    };
    Diagnostic::new(
        codes::E1007,
        *location,
        format!("variable `{name}` cannot be called"),
        reason,
        help,
    )
}

/// E1002: a call whose callee name is not a declared function, with the help
/// for the surrounding position and whether it already names replacing the
/// other operand of an enclosing comparison.
pub(super) fn unknown_callee(location: &Location, name: &str, context: Context) -> Diagnostic {
    // Declaring the function or fixing the name is the first step; when the
    // position needs a particular type or the callee cannot satisfy it, the
    // help names the second step too: a return type plus a comparison for a
    // condition, a statement form where a value is needed
    // without a type, and the bare `return;` in a unit function.
    let declare = "declare the function at the top level with a return type of";
    let (help, names_sibling) = match context {
        Context::Return(needed) => (unknown_callee_return(name, needed), false),
        Context::Tail(expected) if expected != HType::Unit => {
            (unknown_callee_tail(name, expected), false)
        }
        Context::Expected(expected) if expected != HType::Unit => {
            (unknown_callee_expected(name, expected), false)
        }
        Context::Condition => (unknown_callee_condition(name), false),
        Context::Operand(wanted) => (unknown_callee_operand(name, wanted), false),
        Context::OperandSame(other, _) => unknown_callee_operand_same(name, other),
        Context::OperandCut { .. } => unknown_callee_operand_cut(name, context),
        Context::Value => (
            format!(
                "{declare} a value type and call it as `{name}(...)`, or call it as a statement `{name}(...);`."
            ),
            false,
        ),
        Context::Init => (
            format!(
                "{declare} a value type and call it as `{name}(...)` to initialize the variable, or declare it to return nothing and call it as a statement `{name}(...);` first and then initialize the variable with a value such as `0`."
            ),
            false,
        ),
        Context::ExpectedInit(expected) => (
            format!(
                "{declare} `{}` and call it as `{name}(...)` to initialize the variable, or declare it to return nothing and call it as a statement `{name}(...);` first and then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                expected.name(),
                sample_value(expected)
            ),
            false,
        ),
        Context::Expected(HType::Unit) | Context::Tail(HType::Unit) => {
            (unknown_callee_unit_position(name), false)
        }
        Context::Expected(_) | Context::Tail(_) | Context::Discarded => (
            "declare the function at the top level, or fix the spelling of the name.".to_string(),
            false,
        ),
        Context::ConsumeResult | Context::PropagateResult => (
            format!("{declare} a `Result` return type and call it as `{name}(...)` here."),
            false,
        ),
    };
    Diagnostic::new(
        codes::E1002,
        *location,
        format!("unknown function `{name}`"),
        "a call must name a declared function, and no function of this name is declared in the program.",
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// The E1002 help in a `return` value position: a unit function names the
/// statement before a bare `return;`, a value function names the return type
/// and either form of the call.
fn unknown_callee_return(name: &str, needed: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    if needed == HType::Unit {
        // In a function that returns nothing, no user function's result
        // can be returned directly: a unit callee is E1105 and a value
        // callee is E1101, so declaring the function and dropping the
        // return value are both needed.
        format!(
            "declare the function at the top level and call it as a statement `{name}(...);` before a bare `return;`, or remove the unused call and write `return;`."
        )
    } else {
        format!(
            "{declare} `{}` and call it as `{name}(...);` after the return, or pass it as the value of `return`.",
            needed.name()
        )
    }
}

/// The E1002 help in a function's tail value position.
fn unknown_callee_tail(name: &str, expected: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)`, or call it as a statement and give a tail value of type `{}`.",
        expected.name(),
        expected.name()
    )
}

/// The E1002 help in a position with an explicit expected value type.
fn unknown_callee_expected(name: &str, expected: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)`, or declare it to return nothing and use a value of type `{}` instead.",
        expected.name(),
        expected.name()
    )
}

/// The E1002 help in a condition position.
fn unknown_callee_condition(name: &str) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `Bool` and call it as `{name}(...)`, or `Int` and compare the result as in `{name}(...) > 0`, because a condition needs a `Bool`."
    )
}

/// The E1002 help as an operand of an operator that requires `wanted`.
fn unknown_callee_operand(name: &str, wanted: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)` to produce the operand, because the operator needs `{}`.",
        wanted.name(),
        wanted.name()
    )
}

/// The E1002 help as an operand of `==` or `!=`, with whether it names
/// replacing the other operand.
fn unknown_callee_operand_same(name: &str, other: Option<HType>) -> (String, bool) {
    let declare = "declare the function at the top level with a return type of";
    match other {
        Some(HType::Unit) => (
            format!(
                "{declare} `Int` or `Bool` and call it as `{name}(...)`, and replace the `()` operand, because unit cannot be an operand of `==` or `!=`."
            ),
            false,
        ),
        Some(ty) => (
            format!(
                "{declare} `{}` and call it as `{name}(...)`, because the other operand has type `{}` and both operands of `==` or `!=` must have the same type.",
                ty.name(),
                ty.name()
            ),
            true,
        ),
        None => (
            format!(
                "{declare} `Int` or `Bool` and call it as `{name}(...)` so both operands have the same type."
            ),
            true,
        ),
    }
}

/// The E1002 help in an operand cut where the operator's result cannot
/// satisfy the surrounding position; returns the help and whether it names
/// replacing the other operand.
fn unknown_callee_operand_cut(name: &str, context: Context) -> (String, bool) {
    let Context::OperandCut {
        wanted,
        peer,
        result,
        needed,
        kind,
        source,
        produces,
        ..
    } = context
    else {
        return (String::new(), false);
    };
    let declare = "declare the function at the top level with a return type of";
    let step = outer_need_step(kind, needed, result, source, produces).and_clause();
    match wanted {
        Some(wanted) => (
            join_step(
                &format!("{declare} `{}` and call it as `{name}(...)`", wanted.name()),
                &step,
            ),
            false,
        ),
        None if peer == Some(HType::Unit) => (
            join_step(
                &format!(
                    "{declare} `Int` or `Bool` and call it as `{name}(...)`, and replace the `()` operand with a value of the same type"
                ),
                &step,
            ),
            false,
        ),
        None if let Some(ty) = peer => (
            join_step(
                &format!(
                    "{declare} `{}` and call it as `{name}(...)`, or declare it to return the other operand's type",
                    ty.name()
                ),
                &step,
            ),
            true,
        ),
        None => (
            join_step(
                &format!("{declare} `Int` or `Bool` and call it as `{name}(...)`"),
                &step,
            ),
            false,
        ),
    }
}

/// The E1002 help in a valued unit position: declare the function to return
/// nothing and call it as a statement, or return a value and print it.
fn unknown_callee_unit_position(name: &str) -> String {
    format!(
        "declare the function at the top level to return nothing and call it as a statement `{name}(...);`, or declare it to return a value type and print the result in a statement."
    )
}

/// The help for a wrong-argument-count call in the operand of an operator
/// whose own result cannot satisfy the surrounding position: the count
/// fix, the operand or sibling edit, and the outer position step.
/// Returns the help and whether it already names replacing the sibling
/// operand.
fn wrong_argument_operand_cut(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    context: Context,
) -> (String, bool) {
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
        return (String::new(), false);
    };
    let call = format!("pass exactly {expected} argument{plural} to `{name}`");
    let step = outer_need_step(kind, needed, result, source, produces).and_clause();
    // The comparison's repaired side takes this operator's own result
    // type, not the enclosing comparison's `Bool`.
    let repaired = if own == HType::Unit { result } else { own };
    let cut = WrongArgCut {
        name,
        call: &call,
        step: &step,
        callee_return,
        peer,
        peer_wrapped,
        repaired,
    };
    if let Some(wanted) = wanted {
        return wrong_argument_wanted_help(&cut, wanted);
    }
    match peer {
        Some(HType::Unit) => wrong_argument_unit_peer_help(&cut),
        Some(ty) => wrong_argument_typed_peer_help(&cut, ty),
        None => wrong_argument_no_peer_help(&cut),
    }
}

/// Shared inputs for the wrong-argument-count help inside an operator
/// operand: the call fix, the enclosing position step and the sibling
/// operand facts.
#[derive(Clone, Copy)]
struct WrongArgCut<'a> {
    name: &'a str,
    call: &'a str,
    step: &'a str,
    callee_return: HType,
    peer: Option<HType>,
    peer_wrapped: bool,
    repaired: HType,
}

/// The wrong-argument help when the operator requires an operand of a
/// given type.
fn wrong_argument_wanted_help(cut: &WrongArgCut<'_>, wanted: HType) -> (String, bool) {
    let WrongArgCut {
        name,
        call,
        step,
        callee_return,
        peer,
        peer_wrapped,
        repaired,
    } = *cut;
    if callee_return == wanted {
        if let Some(ty) = peer
            && ty != HType::Unit
            && ty != repaired
        {
            return (
                join_step(
                    &format!(
                        "{call} to produce {} value, then change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                        type_article(wanted),
                        ty.name(),
                        operand_article(repaired)
                    ),
                    step,
                ),
                true,
            );
        }
        if peer == Some(HType::Unit) {
            let unwrap = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            // The unit sibling matches this operator's own result
            // type, which is `Bool` for a comparison and `Int` for
            // arithmetic under one.
            return (
                join_step(
                    &format!(
                        "{call} to produce {} value, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                        type_article(wanted),
                        operand_article(repaired)
                    ),
                    step,
                ),
                true,
            );
        }
        return (
            join_step(
                &format!(
                    "{call} and use its `{}` result as the operand",
                    wanted.name()
                ),
                step,
            ),
            false,
        );
    }
    if callee_return == HType::Unit {
        return (
            join_step(
                &format!(
                    "{call}, then call it as a statement first, because the function returns no value, and use {} instead",
                    operand_article(wanted)
                ),
                step,
            ),
            false,
        );
    }
    (
        join_step(
            &format!(
                "{call} and use {} operand instead, because `{name}(...)` returns `{}`",
                type_article(wanted),
                callee_return.name()
            ),
            step,
        ),
        false,
    )
}

/// The wrong-argument help when the sibling operand is the unit value.
fn wrong_argument_unit_peer_help(cut: &WrongArgCut<'_>) -> (String, bool) {
    let WrongArgCut {
        call,
        step,
        callee_return,
        peer_wrapped,
        ..
    } = *cut;
    let clause = match (callee_return == HType::Unit, peer_wrapped) {
        (true, true) => format!(
            "{call}, remove the parentheses around the `()` operand, call both it and the call as statements first, and compare two values of the same type"
        ),
        (true, false) => format!(
            "{call}, call both it and the `()` operand as statements first, and compare two values of the same type"
        ),
        (false, true) => format!(
            "{call} to produce {}, remove the parentheses around the `()` operand and call it as a statement too, then compare the result with another `{}` expression",
            type_article(callee_return),
            callee_return.name()
        ),
        (false, false) => format!(
            "{call} to produce {}, call the `()` operand as a statement too, and compare the result with another `{}` expression",
            type_article(callee_return),
            callee_return.name()
        ),
    };
    (join_step(&clause, step), false)
}

/// The wrong-argument help when the sibling operand is a typed value other
/// than the unit value.
fn wrong_argument_typed_peer_help(cut: &WrongArgCut<'_>, ty: HType) -> (String, bool) {
    let WrongArgCut {
        call,
        step,
        callee_return,
        ..
    } = *cut;
    if callee_return == HType::Unit {
        return (
            join_step(
                &format!(
                    "{call}, then call it as a statement first, because the function returns no value, and compare the `{}` operand with another `{}` expression",
                    ty.name(),
                    ty.name()
                ),
                step,
            ),
            false,
        );
    }
    if callee_return != ty {
        return (
            join_step(
                &format!(
                    "{call} to produce {}, and replace the `{}` operand with {} so both operands have type `{}`",
                    type_article(callee_return),
                    ty.name(),
                    operand_article(callee_return),
                    callee_return.name()
                ),
                step,
            ),
            true,
        );
    }
    (join_step(call, step), false)
}

/// The wrong-argument help for an equality operand with no sibling type of
/// its own; the call's result type decides the comparison wording.
fn wrong_argument_no_peer_help(cut: &WrongArgCut<'_>) -> (String, bool) {
    let WrongArgCut {
        call,
        step,
        callee_return,
        ..
    } = *cut;
    let clause = if callee_return == HType::Unit {
        format!(
            "{call}, then call it as a statement first, because the function returns no value, and compare two values of the same type, either `Int` or `Bool`, replacing the other operand if it is not a value"
        )
    } else {
        format!(
            "{call}, then compare its `{}` result with another `{}` expression, replacing the other operand if it has another type, because both operands must have the same type",
            callee_return.name(),
            callee_return.name()
        )
    };
    (join_step(&clause, step), true)
}

/// The help for a wrong-argument-count call in an equality operand
/// position: when the other operand is unit both sides must be fixed, and
/// when the other operand is unknown or a different type the count fix and
/// the comparison fix are named together. Returns the help and whether it
/// already names replacing the sibling operand.
fn wrong_argument_operand_same(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    other: Option<HType>,
    peer_wrapped: bool,
) -> (String, bool) {
    let mut names_sibling = false;
    let help = match other {
        // The other operand of `==` or `!=` is unit: unit can never be an
        // operand, so fixing the count alone still leaves the comparison
        // rejected (E1104). The help names both steps, because following
        // only the first one leaves the program rejected (REQ-072).
        Some(HType::Unit) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                if peer_wrapped {
                    format!(
                        "{call}, remove the parentheses around the `()` operand, call both it and the call as statements first, and compare two values of the same type, because unit cannot be an operand of `==` or `!=`."
                    )
                } else {
                    format!(
                        "{call}, call both it and the `()` operand as statements first, and compare two values of the same type, because unit cannot be an operand of `==` or `!=`."
                    )
                }
            } else {
                let value = if callee_return == HType::Int {
                    "an `Int` value"
                } else {
                    "a `Bool` value"
                };
                format!(
                    "{call} to produce {value}, and replace the `()` operand with {}, because unit cannot be an operand of `==` or `!=`.",
                    operand_article(callee_return)
                )
            }
        }
        Some(ty) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == ty {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then compare {} value, because the function returns no value.",
                    type_article(ty)
                )
            } else {
                names_sibling = true;
                format!(
                    "{call}, then compare its `{}` result with another `{}` expression, because both operands must have the same type.",
                    callee_return.name(),
                    callee_return.name()
                )
            }
        }
        // Left side of `==` or `!=` before the other type is known: a unit
        // callee still fails as an operand after the count is fixed, and so
        // does a value callee when the other side has another type. The help
        // names both steps, because following only the count leaves the
        // comparison rejected (REQ-072).
        None => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then compare two values of the same type, either `Int` or `Bool`, because the function returns no value and unit cannot be an operand of `==` or `!=`."
                )
            } else {
                names_sibling = true;
                format!(
                    "{call}, then compare its `{}` result with another `{}` expression, because both operands must have the same type.",
                    callee_return.name(),
                    callee_return.name()
                )
            }
        }
    };
    (help, names_sibling)
}

/// The call facts one `E1103` at a wrong argument count is built from.
pub(super) struct WrongArgumentCall<'a> {
    pub(super) location: &'a Location,
    pub(super) name: &'a str,
    pub(super) expected: usize,
    pub(super) found: usize,
    pub(super) context: Context,
    pub(super) callee_return: HType,
    pub(super) parenthesised: bool,
    pub(super) edition: Edition,
}

pub(super) fn wrong_argument_count(call: WrongArgumentCall<'_>) -> Diagnostic {
    let WrongArgumentCall {
        location,
        name,
        expected,
        found,
        context,
        callee_return,
        parenthesised,
        edition,
    } = call;
    let plural = if expected == 1 { "" } else { "s" };
    // Set by an arm whose help names replacing the other operand or both
    // operands of an enclosing comparison; later steps read the fact.
    let mut names_sibling = false;
    let help = match context {
        Context::OperandSame(other, wrapped) => {
            let (help, sibling) =
                wrong_argument_operand_same(name, expected, plural, callee_return, other, wrapped);
            names_sibling = sibling;
            help
        }
        Context::OperandCut { .. } => {
            let (help, sibling) =
                wrong_argument_operand_cut(name, expected, plural, callee_return, context);
            names_sibling = sibling;
            help
        }
        _ => wrong_argument_count_help(name, expected, plural, callee_return, context, edition),
    };
    let help = if parenthesised {
        format!(
            "remove the parentheses around the call and {}",
            lower_first(&help)
        )
    } else {
        help
    };
    Diagnostic::new(
        codes::E1103,
        *location,
        format!(
            "function `{name}` takes {} argument{}, found {found}",
            expected, plural
        ),
        "the number of arguments in a call must equal the number of parameters in the declaration.",
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// Help wording for a wrong argument count at a control-flow position
/// (return, a function tail or a condition).
///
/// Under the M2 edition a statement cannot discard the non-unit result of a
/// call (RFC 0007 REQ-002), so a step that would move a value-returning call
/// to a statement instead names printing or binding its result.
fn wrong_argument_count_control_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    context: Context,
    edition: Edition,
) -> Option<String> {
    let m2_value = edition == Edition::M2 && callee_return != HType::Unit;
    match context {
        Context::Return(needed) => Some(wrong_argument_return_help(
            name,
            expected,
            plural,
            callee_return,
            needed,
            m2_value,
        )),
        Context::Tail(tail) => Some(wrong_argument_tail_help(
            name,
            expected,
            plural,
            callee_return,
            tail,
            m2_value,
        )),
        Context::Condition => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            Some(if callee_return == HType::Bool {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call}, then call it as a statement first and compare a value such as `0 < 1`, because the function returns no value."
                )
            } else {
                format!(
                    "{call} and compare its `{}` result, as in `{name}(...) > 0`, because a condition needs a `Bool`.",
                    callee_return.name()
                )
            })
        }
        _ => None,
    }
}

fn wrong_argument_return_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    needed: HType,
    m2_value: bool,
) -> String {
    if needed == HType::Unit {
        if m2_value && is_printable_type(callee_return) {
            format!(
                "pass exactly {expected} argument{plural} to `{name}` and print its `{}` result in a statement `print({name}(...));` before a bare `return;`, because a unit function cannot return a value and the M2 edition does not allow its result to be discarded.",
                callee_return.name()
            )
        } else if m2_value {
            format!(
                "pass exactly {expected} argument{plural} to `{name}` and consume its `{}` result with `discard {name}(...);` before a bare `return;`, because a unit function cannot return a value, the M2 edition does not allow its result to be discarded.",
                callee_return.name()
            )
        } else {
            format!(
                "pass exactly {expected} argument{plural} to `{name}` and call it as a statement `{name}(...);` before a bare `return;`, because a unit function cannot return a value."
            )
        }
    } else if callee_return == needed {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and return its `{}` result.",
            needed.name()
        )
    } else if m2_value && is_printable_type(callee_return) {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and print its `{}` result in a statement first, then return a value of type `{}`.",
            callee_return.name(),
            needed.name()
        )
    } else if m2_value {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and discard its `{}` result with `discard {name}(...);` first, then return a value of type `{}`.",
            callee_return.name(),
            needed.name()
        )
    } else {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and call it as a statement first, then return a value of type `{}`.",
            needed.name()
        )
    }
}

fn wrong_argument_tail_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    tail: HType,
    m2_value: bool,
) -> String {
    if tail == HType::Unit {
        if m2_value && is_printable_type(callee_return) {
            format!(
                "pass exactly {expected} argument{plural} to `{name}` and print its `{}` result in a statement first, because the M2 edition does not allow its result to be discarded.",
                callee_return.name()
            )
        } else if m2_value {
            format!(
                "pass exactly {expected} argument{plural} to `{name}` and discard its `{}` result with `discard {name}(...);` first, because the M2 edition does not allow its result to be discarded.",
                callee_return.name()
            )
        } else {
            format!("pass exactly {expected} argument{plural} to `{name}`.")
        }
    } else if callee_return == tail {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and use its `{}` result as the tail value.",
            tail.name()
        )
    } else if m2_value && is_printable_type(callee_return) {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and print its `{}` result in a statement first, then give the function a tail value of type `{}`.",
            callee_return.name(),
            tail.name()
        )
    } else if m2_value {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and discard its `{}` result with `discard {name}(...);` first, then give the function a tail value of type `{}`.",
            callee_return.name(),
            tail.name()
        )
    } else {
        format!(
            "pass exactly {expected} argument{plural} to `{name}` and call it as a statement first, then give the function a tail value of type `{}`.",
            tail.name()
        )
    }
}

/// Help wording for a wrong argument count at a value, expected or operand
/// position.
fn wrong_argument_count_value_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    context: Context,
    edition: Edition,
) -> Option<String> {
    let m2_value = edition == Edition::M2 && callee_return != HType::Unit;
    match context {
        Context::ExpectedInit(needed) if needed != HType::Unit => Some({
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == needed {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then initialize the variable with a value of type `{}` such as `{}`, because the function returns no value.",
                    needed.name(),
                    sample_value(needed)
                )
            } else {
                format!(
                    "{call}, then initialize the variable with a value of type `{}` instead, because `{name}(...)` returns `{}`.",
                    needed.name(),
                    callee_return.name()
                )
            }
        }),
        Context::Expected(needed) if needed != HType::Unit => Some({
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == needed {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then supply a value of type `{}` here, because the function returns no value.",
                    needed.name()
                )
            } else {
                format!(
                    "{call}, then supply an expression of type `{}` instead, because `{name}(...)` returns `{}`.",
                    needed.name(),
                    callee_return.name()
                )
            }
        }),
        Context::Operand(wanted) => Some({
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == wanted {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then use {} operand, because the function returns no value.",
                    type_article(wanted)
                )
            } else {
                format!(
                    "{call}, then use an operand of type `{}` instead, because `{name}(...)` returns `{}`.",
                    wanted.name(),
                    callee_return.name()
                )
            }
        }),
        Context::Value | Context::Init => Some({
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then use a value such as `0` here, because the function returns no value."
                )
            } else {
                format!("{call}.")
            }
        }),
        // An operand of an operator whose own result cannot satisfy the
        // surrounding position: an operand with the wrong type would still
        // fail the operator after the count is fixed, and the outer position
        // still needs its edit.
        Context::Expected(HType::Unit) => Some(wrong_argument_unit_tail_help(
            name,
            expected,
            plural,
            callee_return,
            m2_value,
        )),
        // A discarded statement accepts any return type under M1 (the M2
        // discard rule adds its own step in `wrong_argument_count_help`),
        // and a value position accepts any value type, so fixing the count
        // is enough.
        _ => None,
    }
}

/// Help wording for a wrong argument count at a unit tail (`main`, a unit
/// function, or a value `if` branch): under M2 a value-returning call cannot
/// stay a statement either, so the step names printing the result.
fn wrong_argument_unit_tail_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    m2_value: bool,
) -> String {
    let call = format!("pass exactly {expected} argument{plural} to `{name}`");
    if callee_return == HType::Unit {
        format!("{call}.")
    } else if m2_value && is_printable_type(callee_return) {
        format!(
            "{call} and print its `{}` result in a statement `print({name}(...));` instead, because its result cannot be a unit tail and the M2 edition does not allow it to be discarded.",
            callee_return.name()
        )
    } else if m2_value {
        format!(
            "{call} and discard its `{}` result with `discard {name}(...);` instead, because its result cannot be a unit tail, the M2 edition does not allow it to be discarded.",
            callee_return.name()
        )
    } else {
        format!(
            "{call} and call it as a statement `{name}(...);` instead, because its `{}` result cannot be a unit tail.",
            callee_return.name()
        )
    }
}

/// Help wording for a wrong argument count at any other position.
///
/// Under the M2 edition a discarded call whose result is a non-unit value is
/// rejected after its argument count is fixed (RFC 0007 REQ-002), so the
/// help names the discard edit too instead of only the count fix.
/// Whether a value of `ty` can be printed with `print(...)` (`Int` or `Bool`);
/// records and closed variants are rejected by `print` (`E1108`).
fn context_expected_type(context: Context) -> HType {
    match required_type(context) {
        Some(ty) => ty,
        None => HType::Unit,
    }
}

fn is_printable_type(ty: HType) -> bool {
    matches!(ty, HType::Int | HType::Bool)
}

fn wrong_argument_count_help(
    name: &str,
    expected: usize,
    plural: &str,
    callee_return: HType,
    context: Context,
    edition: Edition,
) -> String {
    if is_result_type(callee_return) {
        return format!(
            "pass exactly {expected} argument{plural} to `{name}` and consume its `Result` result with `match` or `?`, or return it from a function with the identical `Result` return type."
        );
    }
    if is_result_type(context_expected_type(context)) {
        return format!(
            "pass exactly {expected} argument{plural} to `{name}` and make its `Result` error and success types match the surrounding `Result` return or tail position."
        );
    }
    if edition == Edition::M2 && context == Context::Discarded && callee_return != HType::Unit {
        if is_printable_type(callee_return) {
            return format!(
                "pass exactly {expected} argument{plural} to `{name}` and consume its `{}` result: bind it with `let`, print it with `print(...)`, discard it with `discard expr;`, or remove the statement.",
                callee_return.name()
            );
        }
        return format!(
            "pass exactly {expected} argument{plural} to `{name}` and consume its `{}` result: bind it with `let`, discard it with `discard expr;`, or remove the statement.",
            callee_return.name()
        );
    }
    wrong_argument_count_control_help(name, expected, plural, callee_return, context, edition)
        .or_else(|| {
            wrong_argument_count_value_help(name, expected, plural, callee_return, context, edition)
        })
        .unwrap_or_else(|| format!("pass exactly {expected} argument{plural} to `{name}`."))
}
