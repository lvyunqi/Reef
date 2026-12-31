//! `print` and string-literal value-position diagnostics (`E1108`–`E1109`, `E1111`).
use super::*;

/// E1108: a `print` argument is neither a string literal, an `Int` nor a
/// `Bool`. In M1 no expression reaches this check; under the M2 edition a
/// record value does.
pub(in crate::sema::check) fn print_argument_type(location: Location, ty: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1108,
        location,
        format!(
            "an argument of `print` must be a string literal, an `Int`, or a `Bool`, found `{}`",
            ty.name()
        ),
        "Reef has no automatic printing for records or variants, and `print` accepts only a string literal, an `Int`, or a `Bool` argument.",
        if matches!(ty, HType::Variant(_)) {
            "match the value with an exhaustive `match` and print the scalar payload or a literal in each arm."
        } else {
            "print a string, an `Int`, or a `Bool` instead, or print a field of the record separately."
        },
    )
}

/// Wraps a `print` argument error raised inside an `if`/`while` condition with
/// the step that moves the `print` to a statement first. Shared verbatim by
/// `Checker::condition` and template condition precheck (`check_cond_bound`).
pub(in crate::sema::check) fn print_condition_arg_error(
    diagnostic: Diagnostic,
    wrapped: bool,
) -> Diagnostic {
    let move_first = if wrapped {
        "remove the parentheses around the `print` and move the `print(...);` to a statement first"
    } else {
        "move the `print(...);` to a statement first"
    };
    diagnostic.append_then_help(&format!(
        "{move_first} and write a `Bool` condition such as `0 < 1`"
    ))
}

pub(in crate::sema::check) fn print_where_value_in(
    location: Location,
    context: Context,
    parenthesised: bool,
) -> Diagnostic {
    // Moving `(print(1));` verbatim to statement position would be E0202, so
    // a parenthesised `print` is told to drop the parentheses first.
    let statement = if parenthesised {
        "remove the parentheses around the `print` and run it as a statement"
    } else {
        "keep the `print(...);` as a statement"
    };
    if let Some(diagnostic) = print_value_required_in(location, context, statement, parenthesised) {
        return diagnostic;
    }
    if let Some(diagnostic) = print_operand_required_in(location, context, statement) {
        return diagnostic;
    }
    if let Context::OperandCut { .. } = context {
        return print_where_value_operand_cut(location, context, statement);
    }
    if parenthesised {
        Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be used where a value is required.",
            "remove the parentheses around the `print` and run it as a statement, then supply a value such as `0` or `false` here.",
        )
    } else {
        print_where_value(location)
    }
}

/// Value-requiring positions for a print that has no value: the statement
/// move plus the value the position needs. Operator operand positions are
/// handled by print_operand_required_in().
pub(in crate::sema::check) fn print_value_required_in(
    location: Location,
    context: Context,
    statement: &str,
    parenthesised: bool,
) -> Option<Diagnostic> {
    if let Some(diagnostic) = print_typed_value_required(location, context, statement) {
        return Some(diagnostic);
    }
    match context {
        Context::Return(_) => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be used as the operand of `return`.",
            format!("{statement}, then write `return;` without a value."),
        )),
        Context::Condition => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be a condition.",
            if parenthesised {
                "remove the parentheses around the `print` and move it to a statement first, then give the condition a `Bool` expression such as `true`."
                    .to_string()
            } else {
                "move the `print(...);` to a statement first, then give the condition a `Bool` expression such as `true`."
                    .to_string()
            },
        )),
        // An operand of an operator: the operand type is known for `-`, `!`,
        // arithmetic, ordering and `&&`/`||`, and for the first side of
        // `==`/`!=` when the other side's type is known. Name that type (or
        // say which comparable type) and the comparison step for `==`/`!=`.
        Context::Init => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot initialize a variable.",
            if parenthesised {
                "remove the parentheses around the `print`, run it as a statement first, then initialize the variable with a value such as `0`."
                    .to_string()
            } else {
                "run the `print(...);` as a statement first, then initialize the variable with a value such as `0`."
                    .to_string()
            },
        )),
        _ => None,
    }
}

/// The value-requiring positions that name a type for a print that has no
/// value: an annotated initializer, a function tail, an expected type and
/// a `return` value.
pub(in crate::sema::check) fn print_typed_value_required(
    location: Location,
    context: Context,
    statement: &str,
) -> Option<Diagnostic> {
    match context {
        Context::ExpectedInit(expected) if expected != HType::Unit => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "{statement}, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        )),
        Context::Tail(expected) if expected != HType::Unit => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "{statement}, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        )),
        Context::Expected(expected) if expected != HType::Unit => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "{statement}, then supply a value of type `{}` here.",
                expected.name()
            ),
        )),
        Context::Return(needed) if needed != HType::Unit => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                needed.name()
            ),
            format!(
                "{statement}, then return a value of type `{}`.",
                needed.name()
            ),
        )),
        _ => None,
    }
}

/// Operator operand positions for a print that has no value: the operand
/// type and comparison step the help names.
pub(in crate::sema::check) fn print_operand_required_in(
    location: Location,
    context: Context,
    statement: &str,
) -> Option<Diagnostic> {
    match context {
        Context::Operand(wanted) => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                wanted.name()
            ),
            format!(
                "{statement}, then use {} as the operand.",
                operand_article(wanted)
            ),
        )),
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                ty.name()
            ),
            format!(
                "{statement}, then use {} as the operand.",
                operand_article(ty)
            ),
        )),
        Context::OperandSame(Some(HType::Unit), wrapped) => {
            let unwrap = if wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            Some(Diagnostic::new(
                codes::E1111,
                location,
                "`print` cannot be used where a value is required",
                "`print` writes a line and produces no value, so it cannot be an operand.",
                format!(
                    "{statement}, {unwrap}call the unit function as a statement too, and compare two values of the same type, either `Int` or `Bool`."
                ),
            ))
        }
        Context::OperandSame(None, _) => Some(Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be an operand.",
            format!(
                "{statement}, then compare two values of the same type, either `Int` or `Bool`."
            ),
        )),
        _ => None,
    }
}

pub(in crate::sema::check) struct PrintOperandCut<'a> {
    statement: &'a str,
    step: &'a str,
    own: HType,
    peer_wrapped: bool,
}

pub(in crate::sema::check) fn print_where_value_operand_cut(
    location: Location,
    context: Context,
    statement: &str,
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
        return print_where_value(location);
    };
    let step = outer_need_step(kind, needed, result, source, produces);
    let reason = match wanted {
        Some(ty) => format!(
            "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
            ty.name()
        ),
        None => {
            "`print` writes a line and produces no value, so it cannot be an operand.".to_string()
        }
    };
    let cut = PrintOperandCut {
        statement,
        step: step.clause(),
        own,
        peer_wrapped,
    };
    let (help, names_sibling) = print_operand_cut_help(&cut, wanted, peer);
    Diagnostic::new(
        codes::E1111,
        location,
        "`print` cannot be used where a value is required",
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// The `print` operand-cut help for the operator's required operand type
/// and sibling operand; returns the help and whether it names replacing
/// the sibling operand.
pub(in crate::sema::check) fn print_operand_cut_help(
    cut: &PrintOperandCut<'_>,
    wanted: Option<HType>,
    peer: Option<HType>,
) -> (String, bool) {
    let PrintOperandCut {
        statement,
        step,
        own,
        peer_wrapped,
    } = *cut;
    // A comparison with a unit sibling must move both calls to
    // statements and compare two values; with a known value sibling
    // only this operand is replaced.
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
                        "{statement}, then use {} as the operand, {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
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
                    "{statement}, then use {} as the operand and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                    operand_article(ty),
                    other.name(),
                    operand_article(ty)
                ),
                step,
            ),
            true,
        ),
        (Some(ty), _) => (
            and_step(
                &format!(
                    "{statement}, then use {} as the operand instead",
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
                        "{statement}, {unwrap}call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                    ),
                    step,
                ),
                false,
            )
        }
        // The repaired side's own type decides the sibling's type,
        // not the comparison's `Bool` result.
        (None, Some(ty)) => {
            let replacement = if own == HType::Unit { ty } else { own };
            (
                and_step(
                    &format!(
                        "{statement}, then use {} as the operand instead",
                        operand_article(replacement)
                    ),
                    step,
                ),
                false,
            )
        }
        (None, None) => (
            and_step(
                &format!("{statement}, then use a comparable expression as the operand instead"),
                step,
            ),
            false,
        ),
    }
}

pub(in crate::sema::check) fn print_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1111,
        location,
        "`print` cannot be used where a value is required",
        "`print` writes a line and produces no value, so it may appear only as a statement or as the tail of a unit block.",
        "move the `print` to statement position, or remove it from this expression.",
    )
}

pub(in crate::sema::check) fn string_outside_print(
    location: Location,
    context: Context,
) -> Diagnostic {
    let reason = "a string literal is not a value in Reef and may appear only directly as an argument of `print`.";
    let (help, names_sibling) = if context == Context::Return(HType::Unit) {
        (
            "a unit function returns with `return;`; print the text in a statement `print(\"...\");` before returning."
                .to_string(),
            false,
        )
    } else {
        string_outside_print_help(context)
    };
    Diagnostic::new(
        codes::E1109,
        location,
        "string literal used outside a `print` argument",
        reason,
        help,
    )
    .with_sibling_operand(names_sibling)
}

/// The E1109 help for a string in `context` outside a unit `return`, with
/// whether it already names replacing the other operand of an enclosing
/// comparison.
pub(in crate::sema::check) fn string_outside_print_help(context: Context) -> (String, bool) {
    let print_text =
        "a string is not a value; print the text with `print(\"...\");` as a statement,";
    // Set by an arm whose help names replacing the other operand or both
    // operands of an enclosing comparison; later steps read the fact.
    let mut names_sibling = false;
    let help = match context {
        Context::Expected(HType::Unit) => {
            "remove the string from the end of the block, or print it with `print(\"...\");` as a statement."
                .to_string()
        }
        Context::Tail(expected) => format!(
            "a string is not a value; print the text with `print(\"...\");` as a statement, then give the function a tail value of type `{}` or an explicit `return`.",
            expected.name()
        ),
        Context::Condition => {
            "a string is not a value; print the text in a separate statement first, then write a `Bool` condition such as `0 < 1`."
                .to_string()
        }
        Context::Init => {
            "a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`."
                .to_string()
        }
        Context::ExpectedInit(expected) => format!(
            "{print_text} then initialize the variable with a value of type `{}` such as `{}`.",
            expected.name(),
            sample_value(expected)
        ),
        Context::Operand(wanted) => format!(
            "a string is not a value; use {} operand, or print the text with `print(...);` as a statement first, then use {} operand.",
            type_article(wanted),
            type_article(wanted)
        ),
        Context::OperandSame(Some(HType::Unit), wrapped) => {
            if wrapped {
                "a string is not a value; print the text with `print(\"...\");` as a statement, remove the parentheses around the `()` operand, call the unit function as a statement, and compare two values of the same type, either `Int` or `Bool`.".to_string()
            } else {
                "a string is not a value; print the text with `print(\"...\");` as a statement, call the unit function as a statement, and compare two values of the same type, either `Int` or `Bool`.".to_string()
            }
        }
        Context::OperandSame(Some(ty), _) => format!(
            "a string is not a value; use {} operand, or print the text with `print(...);` as a statement first and then use {} operand.",
            type_article(ty),
            type_article(ty)
        ),
        Context::OperandSame(None, _) => "a string is not a value; print the text with `print(\"...\");` as a statement, then compare two values of the same type, either `Int` or `Bool`.".to_string(),
        Context::Expected(expected) => format!(
            "{print_text} then supply a value of type `{}` here.",
            expected.name()
        ),
        Context::Return(needed) if needed != HType::Unit => format!(
            "{print_text} then return a value of type `{}`.",
            needed.name()
        ),
        Context::OperandCut { .. } => {
            let (help, sibling) = string_outside_print_operand_cut(context);
            names_sibling = sibling;
            help
        }
        _ => {
            "move the string into a `print` argument, or use an `Int` or `Bool` value here."
                .to_string()
        }
    };
    (help, names_sibling)
}

/// The E1109 help in an operand cut where the operator's result cannot
/// satisfy the surrounding position; returns the help and whether it names
/// replacing the other operand.
pub(in crate::sema::check) fn string_outside_print_operand_cut(context: Context) -> (String, bool) {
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
    // The operand's type alone cannot fix the surrounding
    // position: the operator produces `result` while the
    // position needs `needed`, so the help names both edits.
    // A unit or value peer still needs its own replacement
    // , and a grouped peer is unwrapped before
    // it moves to a statement.
    let step = outer_need_step(kind, needed, result, source, produces);
    match (wanted, peer) {
        (Some(ty), Some(peer_ty)) if peer_ty != HType::Unit && peer_ty != ty => (
            and_step(
                &format!(
                    "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} here and change the other {} operand to {} so both operands of `==` or `!=` have the same type",
                    operand_article(ty),
                    peer_ty.name(),
                    ty.name()
                ),
                step.clause(),
            ),
            true,
        ),
        (None, Some(HType::Unit)) if peer_wrapped => (
            and_step(
                "a string is not a value; print the text with `print(\"...\");` as a statement, remove the parentheses around the `()` operand, call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`",
                step.clause(),
            ),
            false,
        ),
        (None, Some(HType::Unit)) => (
            and_step(
                "a string is not a value; print the text with `print(\"...\");` as a statement, call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`",
                step.clause(),
            ),
            false,
        ),
        (None, Some(ty)) => (
            and_step(
                &format!(
                    "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} instead and compare the two values",
                    operand_article(ty)
                ),
                step.clause(),
            ),
            false,
        ),
        (Some(ty), _) => (
            and_step(
                &format!(
                    "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} here",
                    operand_article(ty)
                ),
                step.clause(),
            ),
            false,
        ),
        (None, None) => (
            and_step(
                "a string is not a value; print the text with `print(\"...\");` as a statement, then use an `Int` or `Bool` value here and compare the two values",
                step.clause(),
            ),
            false,
        ),
    }
}
