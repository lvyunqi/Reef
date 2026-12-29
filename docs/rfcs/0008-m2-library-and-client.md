# RFC 0008: M2 library and client contract

- **Status:** Accepted
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-28
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Accepted 2026-12-29 by the owner.
- **Discussion:** [#394](https://github.com/lvyunqi/Reef/issues/394)

## Summary

Give the six parts of [M2](../development/roadmap.md) one acceptance
workload. A Reef library parses a quantity, keeps its representation private
and returns one of three outcomes to a separately checked client. A change
to the error set exercises the compiler, tools and build cache together.

## Motivation

The [original contract](../design/0002-language-and-tooling.md#a-contract-worked-through)
fits on a page. It exposes a surprising interaction. After a thousand nines
the numeric result cannot succeed, yet the parser still has to examine the
next byte. An early range return would hide a bad digit. A sentinel can
encode the three outcomes in M1, but cannot tell a caller that a fourth
outcome was added. A build cache that only keys on a function's name and
parameter types could conceal the same change.

[Memory](0005-m2-memory-and-values.md), [data types](0006-m2-records-variants-matching.md)
and [consistency](0007-language-consistency-pass.md) are independent drafts.
They leave several incompatible choices open. This RFC proposes observable
acceptance criteria. [Design 0004](../design/0004-m2-library-and-client.md)
gives one concrete implementation and a decision list for the owner.

## Scope and non-goals

The proposed target is Linux x86-64 AOT, a local source tree, one entry
point and no external packages. Package resolution, cross-compilation,
foreign interfaces, concurrency, JIT, proof checking, a general effect
system and an editor protocol are outside this decision.

All requirements below are **provisional and local to RFC 0008**. Acceptance
would adopt the workload and its evidence requirements. It would leave
syntax, diagnostic codes, memory rules and public commands subject to
their own recorded decisions. An unaccepted prerequisite leaves the
corresponding part of M2 open.

## Proposed design

### Parsing and representation

**REQ-200.** M2 MUST preserve the unqualified M1 build path, including its
source rules, failure ordering, diagnostic envelope and output replacement
contract. An M2 selection MUST be explicit and apply to the entire graph.

**REQ-201.** The library MUST accept any valid UTF-8 string. Empty input or
any byte outside ASCII `0` through `9` yields `InvalidDigit`. Among the
remaining strings a mathematical decimal value above 9999 yields
`OutOfRange`. All others yield that value, including arbitrarily many
leading zeros within the input size limit. There is no trimming,
normalization, sign, separator or locale conversion. Invalid UTF-8 is a
separate decoding failure before entry to this function.

**REQ-202.** Parsing an already available view MUST take at most one forward
scan, constant auxiliary storage and no allocation. It MUST NOT trap on
any in-domain input. This excludes constructing the input and reporting
the result. Check the range before any potentially overflowing operation.

**REQ-203.** Success MUST carry a nominal quantity with no public way to
construct an invalid value. Failure MUST carry exactly one closed error
case. The client MUST obtain the integer through a public operation. An
optional value represents absence independently of this result.

**REQ-204.** A match MUST evaluate the subject once, execute one arm and
reject missing or redundant cases. Adding a public error case MUST make
the original exhaustive client fail with the missing case named at its
match. An unhandled result MUST be rejected even with explicit discard.

### Resource and module boundaries

**REQ-205.** A view MUST remain within its owner's lifetime. A live shared
read excludes mutation and transfer. Reusing a moved value or returning a
borrowed view MUST be rejected. A lexical read followed by a mutation after
that read ends MUST be possible.

**REQ-206.** Each live owner MUST be released once on ordinary exits,
including loop exits and propagated failure. Transfer moves this obligation.
An allocation or bounds failure MUST have a specified outcome distinct
from a quantity error. The selected trap policy MUST say whether it unwinds.

**REQ-207.** The library and client MUST occupy distinct modules. The
compiler MUST reject import cycles, undeclared imports, private access and
public signatures that expose private types. The public description MUST
identify the defining module, type identity, parameter modes, result and
complete exported case set.

**REQ-208.** M2 MUST demonstrate a statically bounded generic operation
beside its concrete equivalent, with equivalent results and a failing bound
check. Record the number of emitted instances, object bytes and compile
cost for both. General trait resolution is outside this requirement.

### Tooling and builds

**REQ-209.** A check-only operation MUST resolve and check the selected
graph without emitting an object, invoking a linker, executing code or
replacing the requested executable. A query MUST identify its schema and
source revision. An incomplete answer MUST identify the missing facts.
A stale edit MUST be refused.

**REQ-210.** A mechanical repair MUST have a source range and a checked
replacement derived from the same information as the displayed help.
Speculative edits that choose domain behavior, change ownership or reorder
effects MUST require review. Ordinary text and JSON MUST agree on the
primary diagnostic.

**REQ-211.** Formatting valid source twice MUST give the same bytes as
formatting once and preserve comments and meaning. Test discovery MUST
give stable qualified names. A failed test MUST identify the same case in
a single-case run and in the suite.

**REQ-212.** Incremental and clean builds MUST agree on success, diagnostics,
per-module object bytes for identical inputs, observable output and status.
An implementation-only edit that preserves the public contract and layout
MUST allow reuse of an unaffected client's checks. A changed public case
set MUST invalidate them. Old output MUST survive a failing rebuild.

**REQ-213.** Reuse MUST be bounded and optional. Missing, incomplete or
incompatible entries MUST permit a clean fallback. Report both elapsed
time and disk use independently for building the compiler and for building
a user's graph.

**REQ-214.** The client MUST read the [version 1 cases](../../compiler/tests/quantity/cases.tsv)
as inputs supplied by a test harness in file order. For each input it MUST
emit exactly the expected field followed by LF. On a working output stream
the full run exits 0 with empty stderr. The expected fields stay outside
the program. For example, the last two lines are normative.

```text
Err(OutOfRange)
Err(InvalidDigit)
```

The corpus rows are examples for REQ-201 and a fixed workload for REQ-214.
They do not limit the domain of REQ-201.

## Alternatives considered

- Keep a list of features with isolated demos. This misses the interaction
  between a private change, a closed case set and a cached consumer.
- Use two optional fields for success and failure. Both absent and both
  present remain representable. One closed result encodes the invariant.
- Parse into an Int and then test the limit. A long all-digit input can
  trap first. A bounded accumulator handles it in constant space.
- Make M2 the default immediately. Some successful M1 programs would
  silently change meaning or fail. An explicit edition costs a second
  compatibility test lane while migration is under review.

## Trade-offs and risks

A decimal parser alone cannot establish full resource safety, Unicode
correctness or useful performance on large graphs. Companion cases cover
owner cleanup, slicing a multibyte scalar, growth, specialization and graph
invalidation. Synthetic scale results are reported separately. No speedup,
safety proof or general language readiness follows from this workload.

## Verification

The [delivery and evidence matrix](../development/m2-delivery.md) assigns
each requirement a passing case, a distinguishing failure or mutation,
and an evidence source. Only the M1 scalar comparison can run in this
proposal. Full acceptance requires the M2 programs themselves, checked and
executed through the supported toolchain in GitHub Actions. A host-language
model or successful M1 comparison alone cannot satisfy any M2 gate.

## Compatibility and migration

This draft adds a test workload. M1 source, tooling and accepted RFCs stay
unchanged. Proposed M2-only breaks, their migration, and choices that
disagree with earlier drafts are listed in the
[language design](../design/m2/language.md). A future default switch
requires a separate compatibility decision.

## Decision

Accepted 2026-12-29 by the owner, who took the decision without waiting for
the comment period because no external users depend on the project yet. The
acceptance adopts the workload and evidence requirements above; syntax,
diagnostic codes, memory rules and public commands stay subject to their own
recorded decisions (RFC 0005 to RFC 0007 and the design 0004 decision list).
The default edition stays M1, and M2 is selected explicitly with
`--edition=m2` as recorded in [cli.md](../spec/cli.md) `REQ-080`.
