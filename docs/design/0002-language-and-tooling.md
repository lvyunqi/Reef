# 0002. Language and tools for reviewable changes

**Draft for review.** No adopting RFC. The
[M1 specification](../spec/README.md) and [accepted decisions](../rfcs/README.md)
describe current behavior. This proposal develops the goals in
[0001](0001-initial-proposal.md). The [delivery plan](../development/roadmap.md)
orders the experiments.

## What a reviewer needs

Consider a change to a library that parses quantities. A caller needs the
accepted range, the possible errors, the lifetime of the result and whether
the call can do I/O. A maintainer needs to know which callers need edits
when the range changes. An agent needs the same information in a small,
versioned response tied to the current source. Reading the implementation
of every dependency to answer those questions defeats separate development.

Prefer explicit public signatures, local inference, a single spelling for
each ordinary operation and predictable evaluation order. Preserve checked
arithmetic across build profiles. Judge additions by the errors they catch,
the amount of context required to review them and the cost of rebuilding a
caller. An explicit signature costs some tokens on each declaration and
saves repeated inference across files.

## Lessons to test

| Reference | Proposed Reef choice | Cost or counterexample to test |
| --- | --- | --- |
| [Rust ownership](https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html) and [Result](https://doc.rust-lang.org/std/result/) | Move owned resources, require unique access for mutation and represent expected failure as a value. Reject an implicitly discarded result. | Rust's `must_use` normally warns. Try a stricter error on a discarded write and an explicit handler on each branch. Measure the extra code. |
| [Zig memory management](https://ziglang.org/documentation/0.15.2/#Memory) | Expose allocation at the boundary that owns the storage. Start with owned buffers and scoped views. | A buffer view cannot outlive its owner. Exercise early return, failed growth and cleanup before generalizing allocator parameters. |
| [Elm compiler errors](https://elm-lang.org/news/compiler-errors-for-humans) | Explain the surrounding requirement, the value found and a repair a person can evaluate. | Moving a call can change I/O order. A type-correct replacement alone cannot justify an automatic edit. |
| [TypeScript project references](https://www.typescriptlang.org/docs/handbook/project-references.html) | Check consumers against exported declarations. Include layout and any implementation used for specialization in build dependencies. | A private body edit should spare unrelated type checking. Changing an exported type or inlined body invalidates its consumers. |
| [Go build cache](https://go.dev/cmd/go/#hdr-Build_and_test_caching) | Give each compilation stage explicit inputs, independent verification and bounded storage. | Go documents the risk of changes in external C libraries. Re-link when native inputs cannot be identified reliably. |
| [Anthropic Rattle](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md) | Give contracts a defined meaning and show the evidence for each claim. Publish a guide linked to actual cases. | Check a violated precondition, an incorrect implementation, an unchecked boundary and an interrupted verification run separately. |

## What to take from Rattle

The upstream [language overview](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md)
and [threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md)
are pinned to `3237c1496bb7566637d2bacf51c67d8c984d4e56`. Rattle turns
`requires` and `ensures` clauses in AnTT into proof obligations. Proofs are
about its intermediate representation, MIR. Its backend theorem has a
restricted scope, including a restriction on foreign code. Correct source
lowering remains a trust assumption. Resource exhaustion can still abort a
verified program.

The bootstrap compares the last two optimized compilers and separately
rechecks backend proofs. The final compiler executable itself is unverified.
Upstream estimates four to six hours on 12 cores with 32 GiB for a source
bootstrap. That estimate applies to Rattle. Reef can adopt the discipline of
listing assumptions immediately. Keep experiments with proof checking and
self-hosting outside the normal edit and build cycle.

| Claim | Evidence available in M1 | Boundary to state in a review |
| --- | --- | --- |
| A source expression is well typed | Semantic checks and positive and negative examples | Resolution, typing and lowering are trusted implementations |
| Checked division traps as specified | Generated checks and executed boundary fixtures | The backend, system tools and host still affect execution |
| A diagnostic identifies a failing construct | Code, source position and paired text and JSON tests | The user's intended edit is unknown |
| Identical inputs yield identical object bytes | In-process and cross-process object comparisons | Path, instruction set and toolchain are inputs. Final ELF equality is outside `REQ-088` |

## Proposed language decisions

### Data, errors and resources

1. Start with records and closed variants. Require exhaustive matching on
   closed variants. Adding an error variant should identify existing callers
   that have no branch for it. Use an explicit optional value for absence.
2. Return a typed result for expected failures. Require a match or explicit
   propagation to a compatible return type. Require a written conversion
   when two error domains differ. Preserve the current behavior of integer
   traps. A fallible arithmetic library operation can offer recovery.
3. Copy scalars, move owned buffers and resources, and start with borrows
   confined to the call. Reject a borrowed result until its relationship
   to an owner can be expressed. Define destruction in reverse acquisition
   order on normal exits, including propagation. Specify trap and
   allocation-failure behavior before exposing resource-owning library APIs.
4. Begin with immutable sharing only where the lifetime rule is clear.
   Require an RFC covering cycles, destruction and synchronization before
   adding shared mutable state. Compare the cost of explicit copies with
   retained shared handles on a real parser.

### Modules, libraries and tools

Start with explicit imports and exports, private defaults and acyclic
module dependencies. Resolve local packages from a versioned manifest and
lock external revisions. Keep type checking independent of linking. Start
with concrete types. Evaluate bounded generic specialization against code
size and compile time before exposing unconstrained generics.

Use one compiler representation of each declaration for diagnostics,
documentation, editor queries and dependency analysis. A proposed query
response contains a schema version, source revision, symbol identity,
declaration location, type, parameter ownership, failure variants and
references to applicable rules. Report unknown effects as unknown. Listing
direct calls does not establish purity. A checked effect system needs its
own decision.

As a first tooling experiment, compare the same query on a complete file
and on an incomplete edit. Return partial information with an explicit
status and revision. Reject an edit computed from stale source. Keep the
existing M1 JSON envelope unchanged. A range, related location, edit or
multi-error response needs a versioned interface and compatibility tests.

### A contract worked through

Consider the following **design notation**, outside the M1 grammar.

```text
parse_quantity(text) -> Result<Quantity, ParseError>
    accepts non-empty ASCII digits representing a value in 0..=9999
    returns InvalidDigit for empty input or any non-digit
    returns OutOfRange for a larger all-digit value
    success implies 0 <= result.value <= 9999
```

An arbitrary string is valid input to this API. Making digits a caller
precondition would move malformed input outside the error contract. Check
digits even after detecting an out-of-range prefix. Check the limit before
multiplying so a long input cannot cause an integer trap. A constructor for
`Quantity` can validate the range once and keep the field private.

| Input or change | Expected evidence |
| --- | --- |
| Empty input, `0`, `0009`, `9999`, `10000` | A table test for each result and value |
| A thousand nines followed by `x` | `InvalidDigit` takes precedence and the program does not trap |
| A function returns an invalid successful value | A runtime contract experiment points to the failed postcondition |
| A caller omits `OutOfRange` | Exhaustiveness checking identifies the missing case |
| A future verifier times out | Record an unknown result with the obligation and assumptions. Retain runtime checks |

For each clause record whether it is enforced by a type rule, checked at
runtime, exercised by a named test, proved under stated assumptions or
unverified. Several kinds of evidence can coexist. Reserve a proof claim
for an independently checkable obligation with the precise source, lowered
form, tool version and trusted assumptions recorded. M1 has no contract
syntax or proof checker.
