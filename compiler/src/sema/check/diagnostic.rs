//! Diagnostic constructors for the semantic checker.
//!
//! Each builder returns a [`Diagnostic`] for one rejected shape; the
//! checker chooses which builder to call and this module owns the wording
//! of the reason and help sentences.

use super::*;

#[path = "diagnostic/branch.rs"]
mod branch;
#[path = "diagnostic/print.rs"]
mod print;
#[path = "diagnostic/unit.rs"]
mod unit;

pub(super) use branch::{
    assign_to_immutable, assign_to_parameter_with_local, bare_return_in_value_function,
    bare_return_with_label, block_unit_value, branch_type_mismatch, branch_unit_value,
    discarded_print_value, discarded_symbolic_value, discarded_unit_value,
    discarded_value_with_return_hint, loop_control_outside_loop, missing_if_value,
    non_bool_condition, type_mismatch, type_mismatch_in_main, type_mismatch_in_main_return,
};
pub(super) use print::{
    print_argument_type, print_condition_arg_error, print_where_value, print_where_value_in,
    string_outside_print,
};
pub(super) use unit::{
    missing_value_at_name, missing_value_with_label, type_mismatch_in_unit_return,
    unit_in_unit_return, unit_return_where_value, unit_where_value, unit_where_value_for_init,
    unit_where_value_parenthesised,
};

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

/// The article for a type name: `an` before a vowel, `a` otherwise, from
/// the leading letter of a record name.
fn name_article(name: &str) -> &'static str {
    match name.chars().next().map(|ch| ch.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

/// Returns whether `expr` is wrapped in at least one pair of parentheses.
pub(super) fn is_parenthesised(expr: &ast::Expr) -> bool {
    matches!(expr.kind, ExprKind::Paren(_))
}
