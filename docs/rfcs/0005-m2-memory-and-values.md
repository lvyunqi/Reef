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
