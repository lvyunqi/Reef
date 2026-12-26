//! Declaration checks, name resolution, type checking, and lowering to the
//! typed intermediate form.
//!
//! The rules are specified in `docs/spec/semantics.md`. The checker stops at
//! the first error and reports it as a [`Diagnostic`]; the phase order and the
//! choice of diagnostic follow `docs/spec/diagnostics.md`.

mod check;

pub use check::*;

#[cfg(test)]
mod tests;
