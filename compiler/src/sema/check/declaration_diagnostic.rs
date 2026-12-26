//! Declaration diagnostics for the semantic checker.
//!
//! The builders here explain duplicate function and parameter names, a
//! redeclared `print` builtin, a missing `main`, and a declaration with more
//! parameters than the shared limit allows.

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
