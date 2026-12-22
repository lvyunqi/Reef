# Reef language specification (M1 vertical slice)

Status: **provisional**. This specification was frozen by the project owner for
the first milestone (M1) on 2026-12-21 so that implementation and tests have a
single, reviewable target. It is not an accepted RFC. The draft design proposal
in pull request #2 is informative for this slice; where the two differ, this
document and the documents it links to are the reference for M1.

The M1 slice is intentionally small: integers, booleans, functions,
recursion, `if`/`else`, `while`, `loop`, `return`, `break`, `continue`,
mutable and immutable `let` bindings, checked arithmetic, and `print`. Anything
not stated here is outside the slice; [conformance.md](conformance.md) lists the
known gaps.

## Documents

| Document | Covers |
| --- | --- |
| [lexical.md](lexical.md) | Source text, tokens, literals, comments, positions |
| [grammar.md](grammar.md) | Concrete syntax and operator precedence |
| [semantics.md](semantics.md) | Types, bindings, scopes, control flow, functions |
| [arithmetic.md](arithmetic.md) | Integer model, checked operators, evaluation order, runtime traps |
| [io.md](io.md) | `print`, value formatting, standard output |
| [diagnostics.md](diagnostics.md) | Diagnostic text and JSON formats, code registry |
| [cli.md](cli.md) | `reef` command line, build pipeline, exit codes |
| [conformance.md](conformance.md) | Requirement-to-test traceability and known gaps |

## Conventions

- The key words MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY are normative and
  are used as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119)
  and [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174). Lowercase uses are
  descriptive.
- Every normative requirement carries a stable identifier of the form
  `REQ-NNN`. The identifier is part of the specification; the prose of a
  requirement may be clarified without changing its identifier.
- "MUST" statements bind the compiler, the generated program, or both, as the
  surrounding text says. Requirements that describe the behaviour of a compiled
  program are obligations on the compiler output.
- Examples are illustrative. In a conflict, the normative text wins.
- Source snippets are written in the Reef syntax defined here.

## M1 at a glance

```reef
fn fib(n: Int) -> Int {
    if n < 2 { return n }
    fib(n - 1) + fib(n - 2)
}

fn main() {
    print("fib(30) = ", fib(30))
}
```

`reef build hello.rf -o hello` turns a source file into a native Linux x86-64
executable. Builds and tests run in CI only; see [cli.md](cli.md) for the
pipeline and [conformance.md](conformance.md) for how each requirement is
verified.

## Deliberate simplifications

These are part of the slice, not accidents:

- One integer type, `Int`, with 64-bit two's-complement semantics.
- Statements, not expressions: `if`, `while`, and `loop` are statements;
  `print` has a call form that is accepted only where a statement or a
  discarded or unit-valued block tail is expected. Only the final expression
  of a block can produce a value.
- No module system, no imports, no packages. A program is one source file.
- No overloading, no default arguments, no first-class functions.
- No warnings in M1. Every diagnostic is an error and stops the build after the
  first one.
- Strings are compile-time text for `print`; they are not general values.

## Changing this specification

While M1 is in progress the owner may amend the specification by pull request.
After M1, changes follow the RFC process in [docs/rfcs/README.md](../rfcs/README.md).
A change that alters observable behaviour MUST update the affected tests and
the traceability table in the same change.
