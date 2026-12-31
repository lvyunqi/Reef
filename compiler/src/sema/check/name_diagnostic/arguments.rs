//! `E1103` wrong-argument-count and operand-cut argument diagnostic builders.
use super::*;

/// The help for a wrong-argument-count call in the operand of an operator
/// whose own result cannot satisfy the surrounding position: the count
/// fix, the operand or sibling edit, and the outer position step.
/// Returns the help and whether it already names replacing the sibling
/// operand.
pub(super) fn wrong_argument_operand_cut(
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
    let step = outer_need_step(kind, needed, result, source, produces);
    // The comparison's repaired side takes this operator's own result
    // type, not the enclosing comparison's `Bool`.
    let repaired = if own == HType::Unit { result } else { own };
    let cut = WrongArgCut {
        name,
        call: &call,
        step: step.clause(),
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

/// The wrong-argument help when the operator requires an operand of a
/// given type.
pub(super) fn wrong_argument_wanted_help(cut: &WrongArgCut<'_>, wanted: HType) -> (String, bool) {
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
                and_step(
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
                and_step(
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
            and_step(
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
            and_step(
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
        and_step(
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
pub(super) fn wrong_argument_unit_peer_help(cut: &WrongArgCut<'_>) -> (String, bool) {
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
    (and_step(&clause, step), false)
}

/// The wrong-argument help when the sibling operand is a typed value other
/// than the unit value.
pub(super) fn wrong_argument_typed_peer_help(cut: &WrongArgCut<'_>, ty: HType) -> (String, bool) {
    let WrongArgCut {
        call,
        step,
        callee_return,
        ..
    } = *cut;
    if callee_return == HType::Unit {
        return (
            and_step(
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
            and_step(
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
    (and_step(call, step), false)
}

/// The wrong-argument help for an equality operand with no sibling type of
/// its own; the call's result type decides the comparison wording.
pub(super) fn wrong_argument_no_peer_help(cut: &WrongArgCut<'_>) -> (String, bool) {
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
    (and_step(&clause, step), true)
}

/// The help for a wrong-argument-count call in an equality operand
/// position: when the other operand is unit both sides must be fixed, and
/// when the other operand is unknown or a different type the count fix and
/// the comparison fix are named together. Returns the help and whether it
/// already names replacing the sibling operand.
pub(super) fn wrong_argument_operand_same(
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

pub(in crate::sema::check) fn wrong_argument_count(call: WrongArgumentCall<'_>) -> Diagnostic {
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

/// E1103 for a generic template call whose return type depends on its type
/// parameter (`-> T` or `-> Option<T>`): the call's return `HType` is not
/// known at definition time, so the help must not claim the call returns
/// `()` ("returns no value") or fabricate an `Int` result.
pub(in crate::sema::check) fn wrong_argument_count_symbolic_return(
    location: &Location,
    name: &str,
    expected: usize,
    found: usize,
    context: Context,
    parenthesised: bool,
) -> Diagnostic {
    let plural = if expected == 1 { "" } else { "s" };
    let call = format!("pass exactly {expected} argument{plural} to `{name}`");
    let base = match context {
        Context::Value | Context::Init | Context::SymbolicParam(_) => format!("{call}."),
        Context::Discarded => {
            format!(
                "{call}, then consume the call's result with `let` or `discard expr;` (an implicit non-unit discard is rejected under M2)."
            )
        }
        Context::Condition => {
            format!(
                "{call}; this call returns a type depending on its type parameter, so a condition also needs a comparison producing `Bool`."
            )
        }
        _ => format!(
            "{call}; this call returns a type depending on its type parameter, so make sure the surrounding position accepts that result."
        ),
    };
    let help = if parenthesised {
        format!(
            "remove the parentheses around the call and {}",
            lower_first(&base)
        )
    } else {
        base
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
}

/// Help wording for a wrong argument count at a control-flow position
/// (return, a function tail or a condition).
///
/// Under the M2 edition a statement cannot discard the non-unit result of a
/// call (RFC 0007 REQ-002), so a step that would move a value-returning call
/// to a statement instead names printing or binding its result.
pub(super) fn wrong_argument_count_control_help(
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

pub(super) fn wrong_argument_return_help(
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

pub(super) fn wrong_argument_tail_help(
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
pub(super) fn wrong_argument_count_value_help(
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
pub(super) fn wrong_argument_unit_tail_help(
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
pub(super) fn context_expected_type(context: Context) -> HType {
    match required_type(context) {
        Some(ty) => ty,
        None => HType::Unit,
    }
}

pub(super) fn is_printable_type(ty: HType) -> bool {
    matches!(ty, HType::Int | HType::Bool)
}

pub(super) fn wrong_argument_count_help(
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
