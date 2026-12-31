//! Diagnostic constructors for the semantic checker.
//!
//! Each builder returns a [`Diagnostic`] for one rejected shape; the
//! checker chooses which builder to call and this module owns the wording
//! of the reason and help sentences.

use super::*;

pub(super) fn type_mismatch(location: Location, expected: HType, found: HType) -> Diagnostic {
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

/// The type-mismatch diagnostic for `return expr;` in a function that
/// returns unit. No expression of type `()` can be a return operand
/// (`return g();` is E1105), so suggesting "produce ()" would lead to
/// another error; the help says to drop the value or declare a return type.
pub(super) fn type_mismatch_in_unit_return(location: Location, found: HType) -> Diagnostic {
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

/// The type-mismatch diagnostic for a value in `return expr;` in `main`:
/// `main` has no return type to change, so the ordinary help would lead to
/// E1006. It says to remove the value or print it instead.
pub(super) fn type_mismatch_in_main_return(location: Location, found: HType) -> Diagnostic {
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
pub(super) fn type_mismatch_in_main(location: Location, found: HType) -> Diagnostic {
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

/// E1105 for a unit-valued expression written as the operand of `return`
/// in a function that returns unit (or in `main`). No expression of type
/// `()` can be a return operand, so "call a function that returns a value"
/// would lead to E1101 or E1107; the help names the statement form, `return;`,
/// and the option of declaring a return type instead.
pub(super) fn unit_in_unit_return(location: Location, parenthesised: bool) -> Diagnostic {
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

fn unit_where_value_in(location: Location, context: Context) -> Diagnostic {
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
fn unit_where_value_operand_cut(location: Location, context: Context) -> Diagnostic {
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

/// The inputs of the unit expression's operand-cut branches: the enclosing
/// position step, the operator's own result type and whether the sibling call
/// is parenthesised.
#[derive(Clone, Copy)]
struct UnitOperandCut<'a> {
    step: &'a str,
    own: HType,
    peer_wrapped: bool,
}

/// The unit expression's operand-cut help for the operator's required operand
/// type and sibling operand; returns the help and whether it names replacing
/// the sibling operand.
fn unit_operand_cut_help(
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
                    step.clause(),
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
                step.clause(),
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
                step.clause(),
            ),
            true,
        ),
        (Some(ty), _) => (
            and_step(
                &format!(
                    "call the function as a separate statement first, then use {} here",
                    operand_article(ty)
                ),
                step.clause(),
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
                    step.clause(),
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
                step.clause(),
            ),
            false,
        ),
        (None, None) => (
            and_step(
                "call the function as a separate statement first, then use a value here",
                step.clause(),
            ),
            false,
        ),
    }
}

/// The article for a type name: `an` before a vowel, `a` otherwise, from
/// the leading letter of a record name.
fn name_article(name: &str) -> &'static str {
    match name.chars().next().map(|ch| ch.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

/// Returns "an `Int` expression", "a `Bool` expression" or the matching
/// phrase for a record operand.
pub(super) fn operand_article(ty: HType) -> String {
    match ty {
        HType::Int => "an `Int` expression".to_string(),
        HType::Bool => "a `Bool` expression".to_string(),
        HType::Unit => "a value".to_string(),
        HType::Record(record) => {
            format!("{} `{}` expression", name_article(record.name), record.name)
        }
        HType::Variant(variant) => {
            format!(
                "{} `{}` expression",
                name_article(variant.name),
                variant.name
            )
        }
    }
}

/// Returns "a `Bool`" or "an `Int`" for a type placeholder followed by a noun.
///
/// The article depends on the type name, not on the noun after it, so a
/// template that hard-codes "a `{}`" never reads "a `Int`" or "an `Bool`".
pub(super) fn type_article(ty: HType) -> String {
    match ty {
        HType::Int => "an `Int`".to_string(),
        HType::Bool => "a `Bool`".to_string(),
        HType::Unit => "a `()`".to_string(),
        HType::Record(record) => {
            format!("{} `{}`", name_article(record.name), record.name)
        }
        HType::Variant(variant) => {
            format!("{} `{}`", name_article(variant.name), variant.name)
        }
    }
}

/// E1108: a `print` argument is neither a string literal, an `Int` nor a
/// `Bool`. In M1 no expression reaches this check; under the M2 edition a
/// record value does.
pub(super) fn print_argument_type(location: Location, ty: HType) -> Diagnostic {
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

pub(super) fn print_where_value_in(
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
fn print_value_required_in(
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
fn print_typed_value_required(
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
fn print_operand_required_in(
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

/// The inputs shared by the `print` operand-cut branches: the statement
/// step, the enclosing position step, the repaired side's own type and
/// whether the sibling call is parenthesised.
#[derive(Clone, Copy)]
struct PrintOperandCut<'a> {
    statement: &'a str,
    step: &'a str,
    own: HType,
    peer_wrapped: bool,
}

fn print_where_value_operand_cut(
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
fn print_operand_cut_help(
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
                    step.clause(),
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
                step.clause(),
            ),
            true,
        ),
        (Some(ty), _) => (
            and_step(
                &format!(
                    "{statement}, then use {} as the operand instead",
                    operand_article(ty)
                ),
                step.clause(),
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
                    step.clause(),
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
                    step.clause(),
                ),
                false,
            )
        }
        (None, None) => (
            and_step(
                &format!("{statement}, then use a comparable expression as the operand instead"),
                step.clause(),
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
pub(super) fn unit_where_value_for_init(location: Location, init: &ast::Expr) -> Diagnostic {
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
pub(super) fn unit_where_value_parenthesised(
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
pub(super) fn unit_return_where_value(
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

/// Returns whether `expr` is wrapped in at least one pair of parentheses.
pub(super) fn is_parenthesised(expr: &ast::Expr) -> bool {
    matches!(expr.kind, ExprKind::Paren(_))
}

fn unit_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot be used where a value is required.",
        "call a function that returns a value here, or use this expression as a statement instead.",
    )
}

pub(super) fn print_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1111,
        location,
        "`print` cannot be used where a value is required",
        "`print` writes a line and produces no value, so it may appear only as a statement or as the tail of a unit block.",
        "move the `print` to statement position, or remove it from this expression.",
    )
}

pub(super) fn string_outside_print(location: Location, context: Context) -> Diagnostic {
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
fn string_outside_print_help(context: Context) -> (String, bool) {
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
fn string_outside_print_operand_cut(context: Context) -> (String, bool) {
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

pub(super) fn non_bool_condition(location: Location, keyword: &str, found: HType) -> Diagnostic {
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
pub(super) fn discarded_value(location: Location, found: HType, return_type: HType) -> Diagnostic {
    // A record value cannot be passed to `print` (E1108), so its help never
    // offers printing it.
    let help = if matches!(found, HType::Record(_) | HType::Variant(_)) {
        if return_type == found {
            "bind the value with `let`, discard it with `discard expr;`, return it (removing the function's tail if that return would leave the tail unreachable), or remove the statement or tail expression."
        } else {
            "bind the value with `let`, discard it with `discard expr;`, or remove the statement or tail expression."
        }
    } else if return_type == found {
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
pub(super) fn discarded_unit_value(location: Location, parenthesised: bool) -> Diagnostic {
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
pub(super) fn discarded_print_value(location: Location, parenthesised: bool) -> Diagnostic {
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
pub(super) fn missing_if_value(location: Location, expected: Option<HType>) -> Diagnostic {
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
pub(super) fn branch_unit_value(location: Location, expected: Option<HType>) -> Diagnostic {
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
pub(super) fn block_unit_value(location: Location, expected: Option<HType>) -> Diagnostic {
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
pub(super) fn branch_type_mismatch(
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

pub(super) fn assign_to_immutable(location: &Location, name: &str, parameter: bool) -> Diagnostic {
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
pub(super) fn assign_to_parameter_with_local(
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

pub(super) fn bare_return_in_value_function(
    location: &Location,
    return_type: HType,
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
                return_type.name(),
                sample_value(return_type),
                return_type.name()
            )
        } else {
            format!(
                "return a value of type `{}`, as in `return {};`.",
                return_type.name(),
                sample_value(return_type)
            )
        }
    } else if recursive && completes {
        format!(
            "return a value of type `{}`, as in `return {};`, add a tail value of type `{}` before the closing brace on the completing path, and keep the return type because the recursive call in this function needs it.",
            return_type.name(),
            sample_value(return_type),
            return_type.name()
        )
    } else if recursive {
        format!(
            "return a value of type `{}`, as in `return {};`; the recursive call in this function needs that result type.",
            return_type.name(),
            sample_value(return_type)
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
            return_type.name()
        ),
        "a function that declares a return type must return a value of that type.",
        help,
    )
}

pub(super) fn missing_value_at_name(
    location: &Location,
    name: &str,
    return_type: HType,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1107,
        *location,
        format!("function `{name}` may complete without a value"),
        format!(
            "the body declares the return type `{}` but can reach its closing brace, where it produces no value.",
            return_type.name()
        ),
        format!(
            "add a tail expression of type `{}`, or make every path return a value.",
            return_type.name()
        ),
    )
}

pub(super) fn loop_control_outside_loop(location: &Location, keyword: &str) -> Diagnostic {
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
