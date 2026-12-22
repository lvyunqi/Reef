# RFC 0001: Bound expression nesting with a diagnostic

- **Status:** Accepted
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-22
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Accepted 2026-12-22 by the owner.

## Summary

M1's specification places no bound on how deeply expressions and blocks may
nest. The compiler is recursive, so an input past its stack ends the process
without a diagnostic. This RFC adds a nesting bound to the grammar and a
diagnostic that reports it.

## Motivation

A Rust stack overflow cannot be caught. `reef build` therefore has an input
class where it neither succeeds nor reports an error: the process abort with no
diagnostic, contrary to REQ-078, which says an unexpected failure is reported as
one driver error line. Measured on the implementation before this change, a
chain of about a thousand nested operators ended the process on a host whose
main thread stack is 1 MiB, and 20,000 nested parentheses, 20,000 nested blocks,
or a 20,000-operator prefix chain each ended the process after the pipeline was
moved to a 64 MiB thread.

The current slice mitigates two of these paths without stating a rule: prefix
operators are parsed iteratively, and the pipeline runs on a thread with a
larger stack. Neither is normative, and both only move the threshold.

## Scope and non-goals

**REQ-001.** The grammar MUST bound nesting. Parsing tracks the number of
open levels, accepts a program that reaches 512 levels, and reports `E0204` at
the first token that would open the 513th.

**REQ-002.** Every construct that deepens the syntax tree counts one level: a
block, an expression, each prefix operator, and each binary fold, so the
left-associative chain `a + b + c` counts two levels. A block and the
expression inside it are separate levels, and each argument of a call is its
own expression. The diagnostic is reported at the first token that passes the
bound.

**REQ-003.** The bound counts constructs rather than source parentheses. The
enclosing block and the enclosing initializer or call each use a level before
the first parenthesis in the value, and prefix operators hold their levels
while their operand is parsed, so the source depth that reaches the bound
depends on where the value is written: 510 parentheses around a value in a
`let` initializer reach the bound, and one more is rejected.

**REQ-004.** `E0204` is reported in the three-part diagnostic form of REQ-073
and is registered in the code registry.

`REQ-041` is the next identifier after `semantics.md` `REQ-039`.
`grammar.md` already cites a `REQ-040` of `semantics.md` that does not
exist there; this RFC leaves that citation alone rather than taking the number
over, and the citation is a separate correction.

Non-goals: this RFC does not change any other accepted-program behaviour, does
not introduce a limit on program size, statement count, identifier length, or
number of functions, and does not specify the compiler's stack size.

## Proposed design

The parser holds a counter of open constructs. `expression` and `block` each
increment it on entry and decrement it on exit, a prefix operator charges before
its operand is parsed, and a binary fold charges at its operator, so the counter
returns to zero when a construct completes and separate statements do not
accumulate.

The bound is 512 open constructs. Reaching it is not an error; opening the
513th is, and the diagnostic points at the token that would open it:

```reef
fn main() {
    let x = ((( ... 512 levels ... true ... ))) ;
}
```

reports at the parenthesis that would open the 513th level. A prefix chain
counts per operator, because the tree it builds is dropped recursively even
though it is parsed iteratively; an unbounded chain otherwise ends the process
while the tree is freed. A binary fold counts for the same reason: the chain
`1 + 1 + 1 + ...` folds in one parser frame but builds a tree of one level per
operator, and an unbounded chain ends the process while that tree is checked or
dropped. Both were demonstrated on the implementation.

This text is normative; the identifier, number, and message follow the
diagnostic registry conventions.

## Alternatives considered

- **Do nothing.** Keeps REQ-078 unsatisfied for deep inputs. The project has
  accepted implementation limits elsewhere, but those are listed as gaps rather
  than left as an aborting path, and a gap is honest only when no input reaches
  it. Here any input can.
- **Make every traversal iterative and set no bound.** Removes recursion from
  parsing, checking, generation, and the collector walks, but a tree built by
  the parser is still dropped recursively through `Box<Expr>`, which no
  practical change to the tree type avoids without an explicit arena and drop
  order. It also leaves the bound implicit, so a future recursive pass could
  reintroduce the abort.
- **Report a driver error instead of a diagnostic.** Would satisfy REQ-078
  without a registry entry, but makes an input-dependent limit a compiler
  failure rather than a property of the language, and gives no location.
- **Bound the depth at a much larger number, such as 100,000.** Raises the
  memory a single expression can force and still leaves a threshold that no
  rule states.

## Trade-offs and risks

- Programs that nest deeper than the bound are rejected. This is a breaking
  change for any such program; none is known, and the bound is far above
  hand-written source.
- 512 is an implementation limit placed in the specification. If the compiler
  later needs a smaller stack or a taller tree, the number can be raised by a
  later RFC; `REQ-041` states a number because unspecified limits are what this
  RFC removes.
- The count is of open constructs, so writers cannot compute their exact
  allowance in parentheses. The help text names the fix instead of the number.
- A parity check between the specification text and the constant fails when
  either changes alone, which detects drift rather than preventing it.

## Verification

| Requirement | Method |
| --- | --- |
| REQ-001 | `tests/cli.rs::deeply_nested_expressions_report_the_nesting_limit`: parentheses, nested blocks, prefix chains, an addition chain, and prefix operators around a nested operand each exit 1 with `E0204` and write no output; the deepest accepted case is derived from the limit and must really build |
| REQ-002 | The same test, one case per shape; `nesting_limit_reports_its_diagnostic` asserts the reported location |
| REQ-003 | `nesting_limit_reports_its_diagnostic` asserts the exact column the count produces for one shape |
| REQ-004 | `nesting_limit_reports_its_diagnostic` for the three-part form, `every_registered_code_is_exercised` for the registry |

## Compatibility and migration

Breaking for programs nested past the bound, which did not build reliably
before either. No migration is planned; the help text asks the writer to
simplify the expression or split it into `let` bindings. M1 has no released
artifacts.

## Decision

Accepted 2026-12-22 by the owner, who decided to take the change in the early
part of M1 rather than after a full comment period. The specification carries
the bound as `REQ-041` in [grammar.md](../spec/grammar.md) and the code as
`E0204` in [diagnostics.md](../spec/diagnostics.md); the implementation landed
first and is recorded in [conformance.md](../spec/conformance.md).
