//! Closed-sum diagnostics for the semantic checker (M2 edition, step 06).
//!
//! The builders here explain variant declarations and layouts (E1015 to
//! E1020, with E1014 for the shared limits) and case construction, pattern
//! and match coverage errors (E1122 to E1129). Wording rules: `message` has
//! no trailing period; `reason` and `help` end with a period.

use super::*;
use crate::hir::{VariantCase, VariantType};

/// Joins backticked names as "`a`", "`a` and `b`" or "`a`, `b` and `c`".
fn backticked(names: &[&str]) -> String {
    match names.len() {
        0 => String::new(),
        1 => format!("`{}`", names[0]),
        _ => {
            let head = names[..names.len() - 1]
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{head} and `{}`", names[names.len() - 1])
        }
    }
}

/// E1015: a variant declaration names the same case twice.
pub(super) fn duplicate_case(location: &Location, variant: &str, case: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1015,
        *location,
        format!("case `{case}` is declared more than once in variant `{variant}`"),
        "every case of a closed variant must have a distinct name, because a constructor or pattern names its case by that name alone.",
        "rename or remove one of the two cases.",
    )
}

/// E1016: a declaration uses the reserved built-in type constructor name
/// `Option`.
pub(super) fn reserved_type_name(location: &Location, name: &str) -> Diagnostic {
    let spelling = if name == "Result" {
        "Result<T, E>"
    } else {
        "Option<T>"
    };
    Diagnostic::new(
        codes::E1016,
        *location,
        format!("`{name}` is a reserved built-in type name"),
        format!(
            "`{name}` names the built-in sum type `{spelling}` in the M2 edition and cannot be declared as a record or variant."
        ),
        format!("rename the declaration to a name other than `{name}`."),
    )
}

/// E1017: a case constructor's payload shape is wrong (surplus parentheses
/// on a payload-free case, or missing payload on a case that carries one).
pub(super) fn case_payload_shape(
    location: &Location,
    variant: &VariantType,
    case: &VariantCase,
    surplus: bool,
) -> Diagnostic {
    let full_path = format!("{}::{}", variant.qualifier(), case.name);
    if surplus {
        Diagnostic::new(
            codes::E1017,
            *location,
            format!("case `{full_path}` takes no payload"),
            format!(
                "case `{}` of variant `{}` carries no payload, so `()` is not allowed.",
                case.name, variant.name
            ),
            format!("write `{full_path}` without parentheses."),
        )
    } else {
        let payload = case.payload.unwrap_or(HType::Int);
        Diagnostic::new(
            codes::E1017,
            *location,
            format!("case `{full_path}` requires a payload value"),
            format!(
                "case `{}` of variant `{}` carries one payload of type `{}`, so it must be constructed with one value.",
                case.name,
                variant.name,
                payload.name()
            ),
            format!(
                "pass one value of type `{}` in parentheses, such as `{full_path}({})`.",
                payload.name(),
                sample_value(payload)
            ),
        )
    }
}

/// E1018: a variant type name is used as a value or assignment target.
pub(super) fn variant_as_value(location: &Location, variant: &VariantType) -> Diagnostic {
    let help = if variant.builtin {
        "construct an optional value with `Option::Some(value)` or `Option::None` (with an expected `Option<T>` type), or match an `Option<T>` binding.".to_string()
    } else if variant.is_result() {
        "construct a `Result` value with `Result::Ok(value)` or `Result::Err(error)` in a `Result`-returning position, or handle one with `match`.".to_string()
    } else {
        format!(
            "construct a `{}` value with one of its cases, such as `{}`.",
            variant.name, variant.sample
        )
    };
    Diagnostic::new(
        codes::E1018,
        *location,
        format!("variant type `{}` is not a value", variant.name),
        "a variant type names a closed set of cases, not one value; a value must name a case.",
        help,
    )
}

/// E1019: a qualified case path names a case the type does not declare, or a
/// type that has no cases (such as a record).
pub(super) fn unknown_case(
    location: &Location,
    type_name: &str,
    case_name: &str,
    known_variant: bool,
) -> Diagnostic {
    if known_variant {
        Diagnostic::new(
            codes::E1019,
            *location,
            format!("variant `{type_name}` has no case `{case_name}`"),
            format!("`{case_name}` is not one of the cases declared by variant `{type_name}`."),
            format!(
                "use one of the cases declared by `{type_name}`, or declare `{case_name}` on that variant."
            ),
        )
    } else {
        Diagnostic::new(
            codes::E1019,
            *location,
            format!("`{type_name}` is not a closed variant and has no case `{case_name}`"),
            "only a closed variant type declares cases that can be written as `Type::Case`.",
            "qualify the case with a declared variant name, or use a different expression."
                .to_string(),
        )
    }
}

/// E1020: a layout contains itself through variant payloads or `Option`
/// types (pure record cycles remain E1013).
pub(super) fn recursive_variant_layout(location: &Location, path: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1020,
        *location,
        format!("recursive type layout: {path}"),
        "values of records, closed variants and `Option<T>` are stored inline, so no type can contain itself through fields, payloads or `Option` element types.",
        "break the cycle by removing the recursive field or payload, or replace it with `Int` or a non-recursive type.",
    )
}

/// E1122: a pattern is not valid for the scrutinee's type.
pub(super) fn pattern_type_mismatch(
    location: &Location,
    expected: HType,
    found: &str,
) -> Diagnostic {
    let help = match expected {
        HType::Int => {
            "match an `Int` with integer literal patterns and a final `_` wildcard arm.".to_string()
        }
        HType::Bool => "match a `Bool` with `true` and `false` arms.".to_string(),
        HType::Variant(variant) => {
            let names: Vec<&str> = variant.cases.iter().map(|case| case.name).collect();
            format!(
                "match `{}` with its cases: {}.",
                variant.name,
                backticked(&names)
            )
        }
        HType::Unit | HType::Record(_) => {
            "change the pattern to match the scrutinee's type.".to_string()
        }
    };
    Diagnostic::new(
        codes::E1122,
        *location,
        format!(
            "pattern {found} cannot match a value of type `{}`",
            expected.name()
        ),
        format!(
            "a pattern is checked against the scrutinee's type `{}`, and this pattern belongs to a different type or variant.",
            expected.name()
        ),
        help,
    )
}

/// E1123: two arms cover the same case or the same integer value.
pub(super) fn redundant_arm(location: &Location, what: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1123,
        *location,
        format!("redundant match arm for {what}"),
        "an arm that can never be selected is rejected, so a stale branch cannot stay behind after cases or literals change.",
        "remove the duplicate arm, or keep only one arm for each value.".to_string(),
    )
}

/// E1124: a closed or `Bool` match misses cases, or an `Int` match misses
/// its final wildcard. Reported at the `match` keyword.
/// Missing coverage items (plain names for the message) and a sample
/// pattern for the first missing item (for the help sentence).
pub(super) struct MatchGaps {
    pub(super) names: Vec<String>,
    pub(super) sample: String,
}

pub(super) fn non_exhaustive_match(location: &Location, ty: HType, gaps: &MatchGaps) -> Diagnostic {
    if matches!(ty, HType::Int) {
        return Diagnostic::new(
            codes::E1124,
            *location,
            "non-exhaustive `match` on `Int`: missing a final `_` wildcard arm",
            "an `Int` scrutinee can hold infinitely many values, so a match on `Int` must end with one `_` arm to cover every other integer (including `i64::MIN`).",
            "add a final arm `_ => { ... },` after all integer literal arms.",
        );
    }
    let refs: Vec<&str> = gaps.names.iter().map(String::as_str).collect();
    let names = backticked(&refs);
    let subject = match ty {
        HType::Bool => "boolean values",
        HType::Variant(variant) if variant.builtin => "optional cases",
        HType::Variant(variant) if variant.is_result() => "result cases",
        _ => "cases",
    };
    Diagnostic::new(
        codes::E1124,
        *location,
        format!("non-exhaustive `match`: missing {subject} {names}"),
        "a closed `match` must cover every case of its scrutinee (or both `Bool` values) explicitly so a new case is reported here.",
        format!(
            "add an arm for each missing case before the closing brace, starting with `{} => {{ ... }},`.",
            gaps.sample
        ),
    )
}

/// E1125: a wildcard arm on a closed variant or `Bool`.
pub(super) fn wildcard_on_closed(location: &Location, ty: HType) -> Diagnostic {
    let hint = match ty {
        HType::Bool => "`true` and `false`".to_string(),
        HType::Variant(variant) => {
            let names: Vec<&str> = variant.cases.iter().map(|case| case.name).collect();
            backticked(&names)
        }
        _ => "the declared cases".to_string(),
    };
    Diagnostic::new(
        codes::E1125,
        *location,
        format!(
            "wildcard `_` arm is not allowed when matching `{}`",
            ty.name()
        ),
        "closed `match` expressions on variants and `Bool` must enumerate every case explicitly; `_` is allowed only as the final arm of an `Int` match.",
        format!("replace `_` with explicit arms for {hint}."),
    )
}

/// E1126: an arm appears after a pattern that already covers everything left.
pub(super) fn unreachable_arm(location: &Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1126,
        *location,
        "unreachable match arm after a covering pattern",
        "an earlier arm (a `_` wildcard) already matches every remaining value of the scrutinee, so this arm can never run.",
        "remove this unreachable arm, or move a more specific pattern before the `_` arm.",
    )
}

/// E1127: a case pattern's payload binding shape differs from the case
/// declaration (omitted, surplus, or `_` binding).
pub(super) fn pattern_payload_shape(
    location: &Location,
    ty_name: &str,
    case: &VariantCase,
    problem: &str,
) -> Diagnostic {
    let prefix = if ty_name.starts_with("Option<") {
        "Option"
    } else if ty_name.starts_with("Result<") {
        "Result"
    } else {
        ty_name
    };
    let full = format!("{prefix}::{}", case.name);
    let (message, reason, help): (String, String, String) = match problem {
        "missing" => {
            let payload = case.payload.unwrap_or(HType::Int);
            (
                format!("case pattern `{full}` is missing its payload binding"),
                format!(
                    "case `{}` carries a payload of type `{}`, so a pattern for it must bind that value to a local name.",
                    case.name,
                    payload.name()
                ),
                format!(
                    "write a binding in parentheses, such as `{full}(value)`, and use `value` in the arm body."
                ),
            )
        }
        "surplus" => (
            format!("case pattern `{full}` takes no payload binding"),
            format!(
                "case `{}` carries no payload, so a pattern for it cannot write parentheses or a binding.",
                case.name
            ),
            format!("write the pattern as `{full}` without parentheses."),
        ),
        _ => (
            format!("`_` cannot be a payload binding name in `{full}(_)`"),
            "the M2 edition uses `_` only as a whole-pattern wildcard (on `Int`), never as a discard name for a payload binding.".to_string(),
            format!("bind the payload to an ordinary local name, such as `{full}(value)`."),
        ),
    };
    Diagnostic::new(codes::E1127, *location, message, reason, help)
}

/// E1128: a `match` scrutinee of type `()` (or an unresolvable scrutinee
/// shape), or a case qualifier that is not a variant type name.
pub(super) fn invalid_match_target(location: &Location, ty: HType) -> Diagnostic {
    if ty == HType::Unit {
        return Diagnostic::new(
            codes::E1128,
            *location,
            "`match` scrutinee produces no value (type `()`)",
            "a `match` branches on the shape or value of a scrutinee, and a unit expression carries no value to branch on.",
            "match a value of type `Int`, `Bool` or a closed variant instead.",
        );
    }
    Diagnostic::new(
        codes::E1128,
        *location,
        format!(
            "`{}` is not a closed variant type for a case path",
            ty.name()
        ),
        "the left side of `::` in a case constructor or case pattern must be a closed variant type name (or `Option`), not a value or record.",
        "write a declared variant name (or `Option`) before `::`.",
    )
}

/// E1129: a value-producing arm of a `match` expression produces another
/// type. Reported at the arm's tail expression (or opening brace).
pub(super) fn match_branch_type_mismatch(
    location: &Location,
    expected: HType,
    found: HType,
    change_others: bool,
) -> Diagnostic {
    let help = if change_others {
        format!(
            "change this arm's tail to produce `{}`, or change the other arms to produce `{}`.",
            expected.name(),
            found.name()
        )
    } else {
        format!("change this arm's tail to produce `{}`.", expected.name())
    };
    Diagnostic::new(
        codes::E1129,
        *location,
        format!(
            "match arm has type `{}`, expected `{}`",
            found.name(),
            expected.name()
        ),
        format!(
            "every value-producing branch of a `match` used as a value must produce the same type; this arm produces `{}` while `{}` is required.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1014: a variant declares more cases than the implementation limit.
pub(super) fn too_many_cases(location: &Location, variant: &str, limit: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E1014,
        *location,
        format!("variant `{variant}` declares more than {limit} cases"),
        format!(
            "a variant declaration may have at most {limit} cases, the most the compiler supports."
        ),
        format!("remove cases from `{variant}`, or split its outcomes into smaller variants."),
    )
}

/// E1021: an `Option` constructor such as `Option::None` needs an expected
/// `Option<T>` type to know `T`.
pub(super) fn unresolved_option_type(location: &Location, case: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1021,
        *location,
        format!("cannot infer the element type `T` of `Option::{case}`"),
        "`Option` is generic over its element type `T`, and `None` carries no payload value from which `T` could be inferred.",
        "add a type annotation such as `: Option<Int>` on the binding or signature, or pass an inner value with `Option::Some(value)`.",
    )
}

/// E1128 for a case path qualifier that is not a closed variant type name
/// (a record, local variable or unknown identifier).
pub(super) fn case_path_error(location: &Location, qualifier: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1128,
        *location,
        format!("`{qualifier}` cannot be used as a variant name before `::`"),
        "the left side of `::` in a case constructor or pattern must be a closed variant type name (or `Option`), not a record, variable or unknown name.",
        "replace the qualifier with a declared variant name (or `Option`).",
    )
}
