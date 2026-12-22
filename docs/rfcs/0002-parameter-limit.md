# RFC 0002: Bound function parameters with a diagnostic

- **Status:** Accepted
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-22
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Accepted 2026-12-22 by the owner.

## Summary

M1's specification places no limit on how many parameters a function
declaration may have. A declaration with more than 65,536 parameters passes
the parser and the type checker and then reaches the backend, where Cranelift
indexes a block's parameters with a 16-bit number and its debug assertion
fires: the compiler reports a generic internal error instead of a diagnostic
that names the declaration. This RFC adds a parameter-count limit and a
diagnostic that reports it.

## Motivation

The backend represents the entry block's parameters in a 16-bit index. On the
current implementation a function declaration with 65,537 parameters, never
called, passes parsing and type checking and then aborts the build in
`cranelift-codegen` with `Too many parameters on block`. The driver catches
the panic and reports only a generic internal error with no source location,
contrary to REQ-078's requirement that a diagnostic names its source position
and to the guarantee that an input either builds or is rejected with a
diagnostic.

The bound is also far above anything a hand-written source file contains,
which makes the limit a property of the implementation rather than of the
language. As with the nesting bound of RFC 0001, stating it in the
specification turns a reachable internal failure into a diagnostic.

## Scope and non-goals

**REQ-001.** The grammar MUST bound the number of parameters a function
declaration may have. A function declaration may have at most 1024
parameters; a declaration with more is error `E0205`, reported at the name of
the first parameter past the limit.

**REQ-002.** `E0205` is reported in the three-part diagnostic form of REQ-073
and is registered in the code registry.

Non-goals: this RFC does not change how arguments are checked against
parameters (REQ-033), does not limit the number of arguments in a call, and
does not change any other accepted-program behaviour.

## Proposed design

`semantics.md` gains REQ-042:

> **REQ-042.** A function declaration has at most 1024 parameters. A
> declaration with more is error `E0205` at the name of the first parameter
> past the limit.

The limit is part of the static semantics: the checker rejects a declaration
with more than 1024 parameters before any body is checked, so the backend
never sees a parameter list it cannot index. The diagnostic's location is the
name of the parameter that crosses the limit, so the writer sees where to
make the cut.

## Alternatives considered

- **Do nothing.** Leaves a reachable panic path in a debug build and a
  context-free internal error in a release build.
- **Report a driver error instead of a diagnostic.** Would satisfy REQ-078
  without a registry entry, but makes an input-dependent limit a compiler
  failure rather than a property of the language, and gives no location.
- **Allow any number of parameters and make the backend index wider.** Not
  available from this compiler's code: the Cranelift dependency's block
  parameter index is a `u16` in the IR's value data.
- **Choose the backend's exact bound, 65,536.** Sits at the edge of a
  dependency's internal representation and leaves a whole class of other
  limits unexamined; 1024 is far above practical source and far below it.

## Trade-offs and risks

- A declaration with more than 1024 parameters is rejected where it might
  previously fail later. No such declaration is known in the wild.
- 1024 is an implementation limit placed in the specification. A later RFC
  can change it.

## Verification

| Requirement | Method |
| --- | --- |
| REQ-001 | `sema::tests::parameter_count_limit`: 1024 parameters is accepted, 1025 is rejected with `E0205` at the name of the 1025th parameter; the same for a called function |
| REQ-002 | `tests/diagnostics.rs::parameter_limit_reports_its_diagnostic`: the exact text and JSON forms; `every_registered_code_is_exercised` for the registry |
| REQ-001, textual | `tests/diagnostics.rs::the_specification_states_the_parameter_limit` |

## Compatibility and migration

Breaking for a declaration with more than 1024 parameters, which no program
can compile reliably today. M1 has no released artifacts.

## Decision

Accepted 2026-12-22 by the owner in the early part of M1, as with RFC 0001.
The specification carries the bound as `REQ-042` in
[semantics.md](../spec/semantics.md) and the code as `E0205` in
[diagnostics.md](../spec/diagnostics.md).
