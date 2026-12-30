//! `reef` is the compiler for the Reef programming language.
//!
//! The M1 vertical slice compiles a single source file to a native Linux
//! x86-64 executable: the source is lexed, parsed, type checked, lowered to a
//! small typed intermediate form, translated to Cranelift IR, emitted as an
//! object file, and linked with the system C compiler driver.
//!
//! The normative definition of the language is the specification under
//! `docs/spec/`; this crate is one implementation of it. Entry points:
//!
//! - [`driver::build`] compiles a source file to an executable.
//! - [`diag::Diagnostic`] is the single diagnostic form shared by the text
//!   and JSON renderers.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod ast;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod codegen;
pub mod diag;
pub mod driver;
pub mod edition;
pub mod hir;
mod intern;
pub mod lexer;
pub mod link;
pub mod parser;
#[cfg(test)]
mod repair_tests;
pub mod sema;
pub mod source;
