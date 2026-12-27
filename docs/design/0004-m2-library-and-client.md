# 0004. M2 from a single file to a library and client

**Draft for review.** The proposed [RFC 0008](../rfcs/0008-m2-library-and-client.md)
defines the acceptance contract. This document develops a candidate language
and implementation. None of the M2 examples are supported by
[the M1 compiler](../spec/README.md). The executable baseline below uses M1.

## Start with the change a maintainer has to make

A shop accepts a quantity written in decimal. Its library validates a UTF-8
string and returns a quantity between 0 and 9999 or a specific error. A
client prints the outcome. Later the shop wants a distinct message for
empty input. A maintainer should be able to add one case, locate the
affected match, repair it and rerun only the relevant work. A reviewer
should see which behavior changed, even if the compiler used a warm cache.

| Reader | Question | Read first |
| --- | --- | --- |
| Library author | How do I make invalid quantities unconstructible? | [Library](m2/quantity.rf.txt) and [language rules](m2/language.md) |
| Client author | How do I handle failure and borrow an input? | [Client](m2/main.rf.txt) and [resource rules](m2/ownership.md) |
| Compiler contributor | Where do binding identity, cleanup and layout live? | [Compiler design](m2/compiler.md) |
| Tool author | What can an incomplete edit, query or cached check establish? | [Tools and builds](m2/tools-and-builds.md) |
| Reviewer | What can run now and what blocks completion? | [Delivery and evidence matrix](../development/m2-delivery.md) |

### One public function, one enforceable boundary

```text
pub fn parse_quantity(text: Str) -> Result<Quantity, ParseError>
```

`Str` is a shared UTF-8 view valid for the call. The function cannot keep
it in a record or return it. `Quantity` is a nominal record with one
private field. `value(q)` exposes that field by value. The two public
failure cases are `InvalidDigit` and `OutOfRange`. The caller needs neither
a sentinel nor a separate validity flag. The type system controls access
and handles the case split. The numeric invariant still depends on the
library implementation. In particular, a bug inside the defining module
can construct an invalid quantity.

The proposed [two-file program](m2/main.rf.txt) uses the sibling
[quantity module](m2/quantity.rf.txt). The files keep the suffix `.rf.txt`
until a compiler accepts this edition. In the proposed graph they have
logical names `main.rf` and `quantity.rf`. Its three lines are

```text
Ok(9)
Err(OutOfRange)
Err(InvalidDigit)
```

| Input | Observation | Reason |
| --- | --- | --- |
| `""` | `Err(InvalidDigit)` | At least one ASCII digit is required |
| `"0009"` | `Ok(9)` | Leading zeros do not consume range |
| `"9999"` / `"10000"` | `Ok(9999)` / `Err(OutOfRange)` | Inclusive upper limit |
| `"12量"`, `"１２"`, `"+1"` | `Err(InvalidDigit)` | No normalization, signs or non-ASCII digits |
| A thousand nines followed by `x` | `Err(InvalidDigit)` | Check bytes after a range failure |

### Why the loop is safe to run on long input

At the start of an iteration `0 <= i < len <= Int.MAX`. The index is
in range and advancing it cannot overflow. For an ASCII byte `b` in
`48..57` inclusive, `d = b - 48` lies in `0..9`. With the accumulator
in `0..9999`, appending a digit fits exactly when
`n <= (9999 - d) / 10`. The numerator is nonnegative, so truncation
towards zero gives the required floor. A failing check sets a sticky
flag and skips subsequent arithmetic while continuing to validate bytes.
Leading zeros maintain the invariant for any representable length.

This argument assumes a valid view and the specified checked operations.
It does not verify the lowering or allocator. The proposed tests observe
byte visits and allocation counts as well as result values.

## A baseline that runs before M2

[The versioned table](../../compiler/tests/quantity/cases.tsv) has five
tab-separated fields. The input is `fragment` repeated `repeat` times
followed by `suffix`. Spaces inside fields are data. Empty fields occupy
zero bytes. There are no escapes or embedded tabs or newlines in v1.
Each unique ID names one expected line. Preserve v1 when changing policy.

[The integration test](../../compiler/tests/quantity/mod.rs) first checks
each answer by removing leading zeros and counting digits. It then supplies
only UTF-8 byte values and run lengths to a generated M1 entry point.
[The scalar parser](../../compiler/tests/quantity/scalar.rf) visits each
byte in Reef, encodes the empty, invalid and over-limit states as integers
and prints the outcome. GitHub Actions builds and runs it as part of
`e2e::quantity::scalar_quantity_contract_v1` on Linux x86-64. The harness
checks the complete stdout, stderr and exit status.

For M2, replace only the three calls in the sample entry point with one
`report` call per expanded input in file order. Quote backslashes and
double quotes using Reef escapes. Keep the three-call sample as its own
smoke test. Compare v1 on both paths against the same external expectations.
Test embedded NUL, LF, invalid byte sequences and allocation failure in
separate fixtures. The scalar baseline cannot exercise imports, views,
matching, hidden fields, the cache or cleanup.

## The change that tests the whole design

1. Build and run v1. Capture the declaration of `quantity::parse_quantity`,
   its error type and the identity of the client match.
2. Change the private accumulator to use `n > 999` for this exact upper
   bound. Keep digit validation unchanged. Reuse the client's type check,
   regenerate the library object, relink and compare all v1 observations.
3. In a separate revision add `Empty` before `InvalidDigit` and return it
   only for zero bytes. The function name and return type spelling stay the
   same. A cached consumer still has to recheck. The first failing match
   is on `error` in the client, with missing case `quantity::ParseError::Empty`.
   Report it, withhold the new executable and preserve the old bytes.
4. Add an explicit branch printing `Err(Empty)`. The v2 expectation is a
   one-row override for ID `empty`. All other lines stay byte-identical.
   Keep the v1 oracle unchanged. Run cold and warm, then revert the edit
   and check v1 again. An edit computed against the old client is stale.

## Decisions to take separately

| Decision | Recommendation | Cost and decision boundary |
| --- | --- | --- |
| Edition | Keep plain `reef build` on M1. Select M2 for the entire graph. | Two source profiles need tests. A default switch is deferred. |
| Data | Explicit nominal records, closed variants, restricted patterns and a built-in result | More explicit arms. No fallback that masks a newly added case. Reconcile [0006](../rfcs/0006-m2-records-variants-matching.md). |
| Ownership | Ordinary read, `inout` for exclusive access and `move` for transfer. Views end at the call. | Returning slices and storing references are deferred. Reconcile [0005](../rfcs/0005-m2-memory-and-values.md). |
| Consistency | Value branches, strict discard and comparisons, one statement rule, fixed `Int` | Migrate only opted-in code. Decide each item of [0007](../rfcs/0007-language-consistency-pass.md) against the language ledger. |
| Core library | UTF-8, checked byte operations, simple arrays, vectors and a single `Copy` bound | No custom traits, user destructors, generic data declarations or implicit conversions. |
| Graph | Flat local imports, private by default, explicit public shape | No package resolver, path aliases or cycles. |
| Tooling | One semantic model, check-only and inspection, deterministic format and test discovery | Version public responses separately. Preserve M1 diagnostics. |
| Reuse | AOT first, optional bounded per-module cache, unconditional final link | No JIT or persistent daemon without a measured need. |

The current [roadmap](../development/roadmap.md) and
[design 0002](0002-language-and-tooling.md) supply the workload. The
older [design 0001](0001-initial-proposal.md) also suggested JIT and a
second platform. Those would require separate decisions, platform coverage
and differential evidence. Keep the Rust compiler build and the Reef
application build as separate measurements.

## How to review a slice

First identify the rule and a counterexample that fails only at the intended
stage. For each public change record the owner decision, wording, migration,
source and expected observations. Trace a concrete case from the parser
through binding, typing, ownership, layout, code generation and execution
as far as that change reaches. Keep unfinished proposals out of the M1
guide, CLI, diagnostic registry and conformance table. The
[delivery plan](../development/m2-delivery.md) lists the first independent
changes and the evidence that would close each one.
