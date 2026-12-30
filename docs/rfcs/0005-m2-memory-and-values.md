# RFC 0005: M2 memory safety and value semantics

- **Status:** Draft
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-26
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Pending

## Summary

M1 has three value types with copy semantics (`Int`, `Bool`, `()`) and one
string form usable only as a `print` argument. M2 needs heap values — at
least strings as first-class values and arrays — without asking the
programmer (or an AI writing Reef) to manage memory. This draft proposes a
memory model based on owned values, explicit borrowing where it is needed,
and automatic release, and lists the questions the owner must decide before
implementation. It changes no language rule by itself.

## Motivation

- M1 is memory-safe because it has no heap values. The first heap value
type introduces ownership, aliasing and lifetime questions that must be
answered in the specification before they appear in code.
- The M1 experience shows that small, closed rules are easier to verify
  and to explain than large ones: every rule added in M2 should be checkable
  at compile time, without a garbage collector pause or a runtime borrow
  flag.
- A programmer or model should not have to write a lifetime annotation in
  ordinary code. Explicit annotations should be needed only where the
  compiler cannot decide from a local rule.

## Scope and non-goals

**REQ-001 (draft).** A value of a heap type is owned by exactly one binding,
parameter or return slot unless it is explicitly borrowed. Assigning or
passing an owned value moves it.
**REQ-002 (draft).** A borrow is a reference that cannot outlive the value it
refers to; shared borrows allow reading, exclusive borrows allow writing, and
the two never overlap. The compiler checks this without runtime tracking.
**REQ-003 (draft).** Every owned value is released exactly once when its
owner's scope ends, on normal completion and on any return path; a trap
(or a future panic-like mechanism) is not required to release, and that
rule is stated explicitly.
**REQ-004 (draft).** A string, array or slice index is checked or
compile-time bounded; no operation reads or writes outside its bounds or
uses a value after its release.
**REQ-005 (draft).** Allocation failure is reported as a defined outcome
(abort with a diagnostic or a recoverable error value); the choice is left
to a later RFC.

Non-goals for this RFC: garbage collection, shared-state concurrency rules,
unsafe blocks, custom allocators, and the syntax of the types themselves.
Those are separate RFCs; this one only fixes the ownership and safety
obligations each of them must satisfy.

## Proposed design

1. **Values are owned.** `let s = text;` moves the value into `s`; using `text`
   afterwards is a compile-time error, exactly as an immutable reassignment is
   today.
2. **Borrowing is explicit at the call boundary.** A function that only reads a
   string can take a borrowed parameter; the compiler infers the borrow for
   the call site. Ordinary data passing should not need `&` syntax unless the
   owner decides otherwise.
3. **Release is deterministic.** Release points are lexical (end of the
   owning binding's scope, end of a branch that took ownership). A value that
   is returned is moved out before release.
4. **Bounds are part of the type system first.** A fixed-size array's index
   range can be a constant; slices carry a length checked at the access site.
5. **Error propagation releases what it owns.** A function returning a result
   or an error value releases owned locals on every exit path.

These are obligations, not decisions. The exact syntax, the spelling of a
borrow type, and whether generic parameters are needed belong to the
design RFCs that follow.

## Alternatives considered

- **Reference counting with runtime checks.** Simpler to implement, but adds
  runtime cost and postponed errors; it does not give the compile-time
  guarantee REQ-002.
- **Garbage collection.** Removes ownership errors from the programmer's
  view but needs a runtime and pause semantics that conflict with the M1
  short-lived single-file program model.
- **Unrestricted references with runtime bounds checks only.** Keeps syntax
  simple but does not answer aliasing or use-after-free statically.

## Trade-offs and risks

- Ownership rules add compile-time errors for code that looks natural today;
  the M1 diagnostic style (one clear message plus a valid repair) will be
  needed for the new errors too.
- Borrowing across function boundaries requires either lifetime annotations
  or a restricted, inference-based rule; choosing the restricted rule is
  safer for the first M2 release but less general.
- The verification plan below is a draft; no implementation exists yet.

## Verification

Each requirement needs compile-fail tests (use after move, overlapping
borrows, borrow outliving its owner, out-of-bounds index), a passing control,
and a statement in the specification. The verification plan must reuse the
M1 diagnostic-corpus style: an invalid program, a near valid one, and a
checked repair.

## Compatibility and migration

M2 changes are breaking by definition (pre-1.0). M1 programs remain valid;
a new rule is added only where M1 has no value of that type. No migration
is planned.

## Decision

Pending. The owner records Accepted or Rejected with a date and rationale,
and names the follow-up RFCs (types, borrowing syntax, result values).

## Decision (M2 step 09a static `Str` views)

Accepted for `--edition=m2` on 2026-12-30 as the first text slice of
`docs/development/m2-delivery.md` step 09 and narrowed by
`docs/design/m2/ownership.md`. This records only one non-owning, nonescaping
slice; it does not accept ownership transfer, `move`/`take`/`inout`, heap
owners (`String`, `ByteBuffer`, `Vec`, `Bytes`), allocation, decoding or
arrays, and the overall status of this RFC stays Draft/Pending:

- `Str` is a built-in UTF-8 view type under `--edition=m2` (written `Str` in
  parameter types; `String`, `Bytes`, `ByteBuffer` are not added). In M1,
  `Str` is not a type and string literals keep their M1 `print`-only role.
- A string literal `"..."` is a `Str` expression in every M2 expression
  position that accepts a `Str` (its bytes are valid UTF-8 because the lexer
  builds literals from decoded source scalars plus ASCII escapes, and
  embedded NUL `\0` is ordinary data). Its backing bytes are static
  read-only data living for the whole program, so reading a `Str` never
  outlives its backing storage.
- Nonescaping view boundary: `Str` is accepted in function parameter types,
  intrinsic argument positions and `print` arguments. A `Str` value may not
  be stored in a `let` binding (annotated `Str` or inferred), assigned,
  returned from a function (`-> Str` or `return`/`tail` of `Str`), placed in
  a record field, variant payload, `Option<Str>` or `Result<Str, E>` (or used
  as `E`), nor used as the `T` substitution of `<T: Copy>` (that stays
  `E1137`). Violations are `E1141` located at the `Str` type token, the
  binding name for an inferred `let`, or the offending `Str`-producing
  expression in a storage/return position. Passing a `Str` through several
  nested calls and returning a scalar (`Int`, `Bool`) computed from it is
  legal.
- Compiler-known intrinsics, active under `--edition=m2` only when no
  user function of that name is declared at top level:
  `byte_len(s: Str) -> Int`, `byte_at(s: Str, i: Int) -> Int`,
  `is_boundary(s: Str, i: Int) -> Bool` and `sub_str(s: Str, lo: Int, hi: Int) -> Str`.
  Non-intrinsic-position calls use ordinary parameter count/type diagnostics
  (`E1002`/`E1101`) and `Str` results from `sub_str` follow the same
  nonescaping rules as literals.
- Traps (not `Result` errors; no unwinding; status 70 with the M1 single-line
  trap envelope `error: runtime trap: <cause> at <file>:<line>:<col>`):
  `byte_at` checks `0 <= i < byte_len(s)` before any byte load and traps
  `index out of bounds` at the `byte_at` identifier; `sub_str` first checks
  `0 <= lo <= hi <= byte_len(s)` and traps `index out of bounds` at the
  `sub_str` identifier, then checks that `lo` and `hi` are UTF-8 scalar
  boundaries and traps `invalid text boundary` at the `sub_str` identifier.
  `is_boundary(s, i)` never traps: it returns `false` outside
  `0..=byte_len(s)`, `true` at `0` and `byte_len(s)`, and otherwise `true`
  exactly when byte `i` is not a continuation byte (`byte & 0xC0 != 0x80`).
- `print` accepts `Str` expressions alongside `Int`, `Bool` and literal
  arguments (retaining left-to-right argument evaluation, exact byte
  output with embedded NULs, one trailing LF, and M1 write-error rules).
  `Str` supports no arithmetic, comparison (including `==`/`!=`), boolean
  operators, `if`/`while` truthiness or `match` scrutinee (ordinary operator
  or target diagnostics apply). Registry grows from 72 to 73 codes (`E1141`,
  M2-only); M1 `CASES` stays 143.

### Acceptance record (M2 step 09a)

Evidence lives in `parser::tests::m2_parses_str_parameter_types_only`,
`sema::tests::m2_str_views_and_intrinsics_type_check`,
`sema::tests::m2_str_view_nonstorage_boundary_is_enforced`,
`tests/quantity/mod.rs::str_view_quantity_contract_v1` (single-file
`parse_quantity(text: Str)` from `docs/design/m2/quantity.rf.txt` run on all
27 `cases.tsv` rows), `tests/e2e.rs::m2_str_views_utf8_boundaries_and_traps_through_aot`
and `tests/diagnostics.rs::every_registered_code_is_exercised`.
