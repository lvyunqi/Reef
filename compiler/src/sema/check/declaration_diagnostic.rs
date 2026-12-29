//! Declaration diagnostics for the semantic checker.
//!
//! The builders here explain duplicate function and parameter names, a
//! redeclared `print` builtin, a missing `main`, a declaration with more
//! parameters than the shared limit allows, and the M2 duplicate or
//! parameter-shadowing `let`.

//! Wording rules: `message` has no trailing period; `reason` and `help` are
//! complete sentences ending with a period.

use super::*;

pub(super) fn duplicate_function(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1003,
        *location,
        format!("function `{name}` is declared more than once"),
        "every function name must be unique, because a call names its target by that name alone.",
        "rename one of the two functions, or remove the duplicate declaration.",
    )
}

/// `print` is a builtin name, not a user function; declaring one is E1003
/// at the name, worded for a single declaration that reuses the builtin.
pub(super) fn redeclare_print(location: &Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1003,
        *location,
        "function `print` cannot be declared: the name is reserved for the builtin",
        "the builtin `print` is not a user function and its name cannot be declared or shadowed.",
        "rename the function to another name.",
    )
}

pub(super) fn missing_main() -> Diagnostic {
    Diagnostic::new(
        codes::E1005,
        Location::start(),
        "the program has no `main` function",
        "a Reef program starts executing at the function named `main`, and this file does not define one.",
        "add `fn main() { }` at the top level of the program.",
    )
}

pub(super) fn duplicate_param(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1004,
        *location,
        format!("parameter `{name}` is declared more than once"),
        "two parameters of one function cannot share a name, because a use of that name would be ambiguous.",
        "rename one of the parameters.",
    )
}

/// The M2 diagnostic for a `let` whose name is already bound in the same
/// block (RFC 0007 REQ-005).
pub(super) fn duplicate_binding(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1009,
        *location,
        format!("variable `{name}` is already declared in this block"),
        "the M2 edition does not allow a `let` to declare a name that is already bound in the same block.",
        "rename the new binding, or change the earlier binding to `let mut` and assign to it when the value must change.",
    )
}

/// The M2 diagnostic for a `let` that shadows a function parameter
/// (RFC 0007 REQ-005).
pub(super) fn shadowed_parameter(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1009,
        *location,
        format!("variable `{name}` shadows a parameter"),
        "the M2 edition does not allow a `let` to shadow a parameter of the function.",
        "rename the new binding so the parameter keeps its name.",
    )
}

pub(super) fn too_many_parameters(location: &Location, name: &str, found: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E0205,
        *location,
        format!(
            "function `{name}` declares {found} parameters, more than the limit of {MAX_FUNCTION_PARAMETERS}"
        ),
        format!(
            "a function declaration may have at most {MAX_FUNCTION_PARAMETERS} parameters, the most the compiler can compile."
        ),
        "split the function into smaller functions, or pass fewer parameters.",
    )
}
