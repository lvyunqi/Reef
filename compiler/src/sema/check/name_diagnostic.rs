//! Name and call diagnostic builders for the semantic checker.
//!
//! Keeps undefined-name, assignment-target and function-return-type
//! diagnostics and re-exports the callable and argument-count builders.

use super::*;

#[path = "name_diagnostic/arguments.rs"]
mod arguments;
#[path = "name_diagnostic/callable.rs"]
mod callable;
#[path = "name_diagnostic/value.rs"]
mod value;

pub(super) use arguments::{wrong_argument_count, wrong_argument_count_symbolic_return};
pub(super) use callable::{
    unknown_callee, variable_called_as_function, variable_called_as_function_symbolic,
};
pub(super) use value::{
    function_as_assignment_target, function_used_as_symbolic_return, function_used_as_value,
};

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
    let step = outer_need_step(kind, needed, result, source, produces);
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
        and_step(&format!("{declared}{peer_clause}"), step.clause()),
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

struct WrongArgCut<'a> {
    name: &'a str,
    call: &'a str,
    step: &'a str,
    callee_return: HType,
    peer: Option<HType>,
    peer_wrapped: bool,
    repaired: HType,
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
