//! `E1007` variable-called and `E1002` unknown-callee diagnostic builders.
use super::*;

/// The help for a variable name called as a function in the operand of an
/// operator whose own result cannot satisfy the surrounding position: the
/// argument-list removal, operand or sibling edit, and the outer position
/// step. Returns the help and whether it already names the sibling operand.
pub(super) fn variable_called_operand_cut(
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
    let step = outer_need_step(kind, needed, result, source, produces);
    let help = match wanted {
        Some(wanted) if variable_type == wanted && peer == Some(HType::Unit) => {
            let unwrap = if peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            names_sibling = true;
            and_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value as the operand, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    wanted.name(),
                    operand_article(wanted)
                ),
                step.clause(),
            )
        }
        Some(wanted) if variable_type == wanted => and_step(
            &format!(
                "remove the argument list after `{name}` to use its `{}` value as the operand",
                wanted.name()
            ),
            step.clause(),
        ),
        Some(wanted) => and_step(
            &format!(
                "the operator needs an operand of type `{}` and `{name}` has type `{}`, so use an expression of type `{}` instead",
                wanted.name(),
                variable_type.name(),
                wanted.name()
            ),
            step.clause(),
        ),
        None if peer == Some(HType::Unit) => {
            names_sibling = true;
            and_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value, call the `()` operand as a statement, and replace the `()` operand with a value of the same type, namely {}, so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    operand_article(variable_type)
                ),
                step.clause(),
            )
        }
        None if matches!(peer, Some(ty) if ty == variable_type) => and_step(
            &format!(
                "remove the argument list after `{name}` to use its `{}` value",
                variable_type.name()
            ),
            step.clause(),
        ),
        None if let Some(ty) = peer => {
            names_sibling = true;
            and_step(
                &format!(
                    "remove the argument list after `{name}` to use its `{}` value, and change the `{}` operand to `{}` so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    ty.name(),
                    variable_type.name()
                ),
                step.clause(),
            )
        }
        None => and_step(
            &format!(
                "remove the argument list after `{name}`, or rename the call to the function you meant"
            ),
            step.clause(),
        ),
    };
    (help, names_sibling)
}

/// E1007: a variable name used as the callee of a call, with the help for
/// the surrounding position and whether it already names replacing the other
/// operand of an enclosing comparison.
pub(in crate::sema::check) fn variable_called_as_function(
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
        Context::SymbolicParam(_) => format!(
            "remove the argument list after `{name}`, or call a declared function producing the value required by the surrounding type parameter position."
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
pub(super) fn variable_called_condition(name: &str, variable_type: HType) -> String {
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
pub(super) fn variable_called_return(
    name: &str,
    variable_type: HType,
    enclosing_return: HType,
) -> String {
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
pub(super) fn variable_called_expected(
    name: &str,
    variable_type: HType,
    expected: HType,
) -> String {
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
pub(super) fn variable_called_operand(name: &str, variable_type: HType, wanted: HType) -> String {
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
pub(super) fn variable_called_operand_same(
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
pub(super) fn variable_called_tail(name: &str, variable_type: HType, expected: HType) -> String {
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
pub(super) fn variable_called_as_function_init(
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

/// E1007 for a visible local variable whose type is symbolic (`T`) or not
/// independently known during generic precheck: reports the variable call
/// without inventing an `Int`/`Bool` type in its help sentence.
pub(in crate::sema::check) fn variable_called_as_function_symbolic(
    location: &Location,
    name: &str,
    context: Context,
) -> Diagnostic {
    let reason = "a variable cannot be called, and only declared functions can be called.";
    let help = match context {
        Context::Discarded => {
            "remove this expression, or call a declared function instead; a variable cannot be called."
                .to_string()
        }
        _ => format!(
            "remove the argument list after `{name}`, or rename the call to the function you meant."
        ),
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
pub(in crate::sema::check) fn unknown_callee(
    location: &Location,
    name: &str,
    context: Context,
) -> Diagnostic {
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
        Context::SymbolicParam(_) => (
            format!(
                "{declare} a value type compatible with the surrounding type parameter position and call it as `{name}(...)` here."
            ),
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
pub(super) fn unknown_callee_return(name: &str, needed: HType) -> String {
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
pub(super) fn unknown_callee_tail(name: &str, expected: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)`, or call it as a statement and give a tail value of type `{}`.",
        expected.name(),
        expected.name()
    )
}

/// The E1002 help in a position with an explicit expected value type.
pub(super) fn unknown_callee_expected(name: &str, expected: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)`, or declare it to return nothing and use a value of type `{}` instead.",
        expected.name(),
        expected.name()
    )
}

/// The E1002 help in a condition position.
pub(super) fn unknown_callee_condition(name: &str) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `Bool` and call it as `{name}(...)`, or `Int` and compare the result as in `{name}(...) > 0`, because a condition needs a `Bool`."
    )
}

/// The E1002 help as an operand of an operator that requires `wanted`.
pub(super) fn unknown_callee_operand(name: &str, wanted: HType) -> String {
    let declare = "declare the function at the top level with a return type of";
    format!(
        "{declare} `{}` and call it as `{name}(...)` to produce the operand, because the operator needs `{}`.",
        wanted.name(),
        wanted.name()
    )
}

/// The E1002 help as an operand of `==` or `!=`, with whether it names
/// replacing the other operand.
pub(super) fn unknown_callee_operand_same(name: &str, other: Option<HType>) -> (String, bool) {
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
pub(super) fn unknown_callee_operand_cut(name: &str, context: Context) -> (String, bool) {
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
    let step = outer_need_step(kind, needed, result, source, produces);
    match wanted {
        Some(wanted) => (
            and_step(
                &format!("{declare} `{}` and call it as `{name}(...)`", wanted.name()),
                step.clause(),
            ),
            false,
        ),
        None if peer == Some(HType::Unit) => (
            and_step(
                &format!(
                    "{declare} `Int` or `Bool` and call it as `{name}(...)`, and replace the `()` operand with a value of the same type"
                ),
                step.clause(),
            ),
            false,
        ),
        None if let Some(ty) = peer => (
            and_step(
                &format!(
                    "{declare} `{}` and call it as `{name}(...)`, or declare it to return the other operand's type",
                    ty.name()
                ),
                step.clause(),
            ),
            true,
        ),
        None => (
            and_step(
                &format!("{declare} `Int` or `Bool` and call it as `{name}(...)`"),
                step.clause(),
            ),
            false,
        ),
    }
}

/// The E1002 help in a valued unit position: declare the function to return
/// nothing and call it as a statement, or return a value and print it.
pub(super) fn unknown_callee_unit_position(name: &str) -> String {
    format!(
        "declare the function at the top level to return nothing and call it as a statement `{name}(...);`, or declare it to return a value type and print the result in a statement."
    )
}
