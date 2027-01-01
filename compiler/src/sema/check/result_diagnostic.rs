//! Typed-failure diagnostics for the semantic checker (M2 edition, step 08).
//!
//! Covers `E1130` to `E1136` plus the semantic `E0201` for a malformed
//! written `Result` type arity. Wording rules: `message` has no trailing
//! period; `reason` and `help` end with a period, and `help` never
//! contains an unsubstituted brace placeholder.

use super::*;

/// E1130: a `Result<T, E>` value is placed in a storage position.
pub(super) fn result_stored(location: &Location, type_label: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1130,
        *location,
        format!("result value of type `{type_label}` cannot be stored here"),
        "`Result<T, E>` is a transient must-use value, not a storable value: storing it in a `let` binding, parameter, record field, variant payload or `Option` element is not allowed.",
        "consume the `Result` immediately with `match` or `?`, or forward it from a function returning the identical `Result` type.".to_string(),
    )
}

/// E1131: a `Result<T, E>` value is discarded or forwarded to a position
/// that does not return the identical `Result` type.
pub(super) fn result_discarded(location: &Location, type_label: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1131,
        *location,
        format!("result value of type `{type_label}` is discarded here"),
        "ignoring a returned `Result` (implicitly, with `discard`, in `print` or by dropping it on return) would lose a failure that the caller must handle.",
        "handle it with `match` over `Result::Ok` and `Result::Err`, propagate it with `?` in a function returning a matching `Result`, or forward it as this function's `Result` return or tail value."
            .to_string(),
    )
}

/// E1132: postfix `?` on an expression whose type is not `Result<T, E>`.
pub(super) fn question_non_result(location: &Location, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1132,
        *location,
        format!(
            "postfix `?` requires a `Result<T, E>` operand, found `{found}`",
            found = found.name()
        ),
        "only `Result<T, E>` has success and failure cases to unwrap and propagate; `Option<T>` and scalar values do not propagate with `?`.",
        "remove the `?`, or apply `?` to a call returning `Result<T, E>` (handle an `Option<T>` explicitly with `match`).".to_string(),
    )
}

/// E1133: postfix `?` in `main` or a function whose return type is not
/// `Result`.
pub(super) fn question_in_non_result_fn(location: &Location, return_type: HType) -> Diagnostic {
    let label = if return_type == HType::Unit {
        "()"
    } else {
        return_type.name()
    };
    question_in_non_result_fn_with_label(location, label)
}

/// E1133 for a written return-type label that is not an `HType` yet (such as
/// the symbolic parameter `T` or `Option<T>` in a generic template).
pub(super) fn question_in_non_result_fn_with_label(
    location: &Location,
    return_type_label: &str,
) -> Diagnostic {
    let where_text = format!("a function returning `{return_type_label}`");
    Diagnostic::new(
        codes::E1133,
        *location,
        format!("postfix `?` cannot propagate from {where_text}"),
        "the `Err` branch of `?` returns early from the enclosing function, which is only possible in a non-`main` function whose return type is `Result<_, E>`.",
        "handle the `Result` locally with an exhaustive `match`, or declare a non-`main` function returning `Result<_, E>` with the same error type and use `?` there."
            .to_string(),
    )
}

/// E1134: error domain of `?` differs from the enclosing return error type.
pub(super) fn question_error_domain(
    location: &Location,
    operand_err: &str,
    return_err: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1134,
        *location,
        format!(
            "error type mismatch in `?`: operand error `{operand_err}` differs from function error `{return_err}`"
        ),
        "`?` returns the failure payload unchanged in the enclosing function's `Err` case and never converts between error types implicitly.",
        format!(
            "handle the call with an explicit `match` that maps `{operand_err}` to `{return_err}` (returning `Result::Err` for the failure), or change the enclosing function's `Result` error type to `{operand_err}`."
        ),
    )
}

/// E1135: a `Result::Ok` / `Result::Err` constructor without an expected
/// `Result<T, E>` return or tail type.
pub(super) fn result_constructor_unresolved(location: &Location, case: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1135,
        *location,
        format!("cannot infer the `Result` type parameters of `Result::{case}` here"),
        "`Result::Ok` and `Result::Err` take both `T` and `E` from the declared `Result<T, E>` return or tail type of the enclosing function or branch; this position supplies no expected `Result` type.",
        format!(
            "place this `Result::{case}(...)` in a `return` statement or tail position of a function declared with a `Result<T, E>` return type (or match a `Result` and return a `Result` from each arm)."
        ),
    )
}

/// E1136: invalid `Result<T, E>` type argument at `location`.
pub(super) fn result_type_argument(
    location: &Location,
    param: &str,
    reason_detail: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1136,
        *location,
        format!("invalid type argument `{param}` for `Result<T, E>`: {reason_detail}"),
        format!(
            "the success type `T` must be a storable non-unit value and not `Result`, and the failure type `E` must be a user-declared closed variant; `{param}` does not satisfy that rule ({reason_detail})."
        ),
        "use a non-unit storable type such as `Int`, `Bool` or a record for `T`, and declare a closed variant (for example `variant ParseError` with explicit cases) for `E`."
            .to_string(),
    )
}

/// E0201 in sema for a written `Result` type with the wrong type arity
/// (bare `Result` or `Result<T>`).
pub(super) fn result_arity(location: &Location, found: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E0201,
        *location,
        format!("expected `<T, E>` after `Result`, found {found}"),
        "`Result` is a type constructor of exactly two type arguments and cannot be written bare or with one argument.",
        "write `Result<T, E>` with a storable success type `T` and a user-declared closed variant `E`."
            .to_string(),
    )
}

/// Shared postfix `?` operand / enclosing-return type rule:
/// 1. a known concrete operand must be `Result<T, E>` (`E1132` at `?`);
/// 2. the enclosing position must permit `Result` propagation (`enclosing_variant`
///    is `None` -> `E1133` at `?` naming `enclosing_label`);
/// 3. when both operand and enclosing error types are known, the operand `Err`
///    payload type must equal the enclosing `Err` payload type (`E1134` at `?`).
///
/// `operand_ty` is `None` for a symbolic operand type that cannot be decided
/// until instantiation. Shared verbatim by `Checker::infer_propagate` and
/// template precheck (`check_propagate_htype`); template-only symbolic `T`
/// return labels (`question_in_non_result_fn_with_label`) and inner operand
/// expression checks stay in each caller.
pub(in crate::sema::check) fn propagate_type_rule(
    location: &Location,
    operand_ty: Option<HType>,
    enclosing_variant: Option<&'static crate::hir::VariantType>,
    enclosing_label: HType,
) -> Result<(), Diagnostic> {
    if let Some(oht) = operand_ty {
        let is_result = matches!(oht, HType::Variant(v) if v.is_result());
        if !is_result {
            return Err(question_non_result(location, oht));
        }
    }
    let Some(enclosing_variant) = enclosing_variant else {
        return Err(question_in_non_result_fn(location, enclosing_label));
    };
    if let Some(HType::Variant(ov)) = operand_ty {
        let oerr = ov.case("Err").and_then(|c| c.payload).unwrap_or(HType::Int);
        let rerr = enclosing_variant
            .case("Err")
            .and_then(|c| c.payload)
            .unwrap_or(HType::Int);
        if oerr != rerr {
            return Err(question_error_domain(location, oerr.name(), rerr.name()));
        }
    }
    Ok(())
}
