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

**REQ-001 (core ownership accepted for the M2 edition on 2027-01-02, narrowed to call-scoped loans).** A value of a heap type is owned by exactly one binding,
parameter or return slot unless it is explicitly borrowed. Assigning or
passing an owned value moves it.
**REQ-002 (call-scoped loans accepted for the M2 edition on 2027-01-02).** A borrow is a reference that cannot outlive the value it
refers to; shared borrows allow reading, exclusive borrows allow writing, and
the two never overlap. The compiler checks this without runtime tracking.
**REQ-003 (deterministic release accepted for the M2 edition on 2027-01-02).** Every owned value is released exactly once when its
owner's scope ends, on normal completion and on any return path; a trap
(or a future panic-like mechanism) is not required to release, and that
rule is stated explicitly.
**REQ-004 (bounds checks accepted for the M2 edition on 2027-01-02).** A string, array or slice index is checked or
compile-time bounded; no operation reads or writes outside its bounds or
uses a value after its release.
**REQ-005 (allocation failure outcome accepted for the M2 edition on 2027-01-02: trap).** Allocation failure is reported as a defined outcome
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

Pending overall (general references and user-declared heap types stay open).

- **Ownership and text/container core accepted for the M2 edition on 2027-01-02.**
  On 2027-01-02 the owner instructed that Step 09 (text and collections) proceed
  without waiting for a 7-day comment period because the project is still in
  early development and has no external users depending on it. For
  `--edition=m2` this decision narrows REQ-001 to REQ-005 to the call-scoped
  loan rules of `docs/design/m2/ownership.md` and the value categories of
  `docs/design/m2/language.md`:
  - Five value classes govern every type: `Copy` (`Int`, `Bool`, and records,
    variants, `Option<T>` and `Array<T, N>` whose complete stored layout is
    `Copy`), `Owner` (`String`, `ByteBuffer`, `Vec<T>`, and records, variants or
    `Option<T>` containing an `Owner` field or element), `View` (`Str`, `Bytes`,
    `Slice<T>`), `Result` (`Result<T, E>`) and `Unit`.
  - A source string literal is `Str` (a view over static UTF-8 bytes, embedded
    NUL allowed, no terminator in its logical byte length).
    `string_from(s: Str) -> String` copies bytes into an independent heap
    owner; `as_str(s: String) -> Str` borrows an owner's storage. `Bytes` is a
    read-only byte view (`b[i]` yields `Int` in `0..=255`, `len` counts bytes);
    `ByteBuffer` is its byte owner (`buffer()`, `push_byte(inout b, x)`).
    `Slice<T>` is a call-scoped element view and `Vec<T>` is a `Copy`-element
    owner (`slice(a, lo, hi)`, `len`, `push(inout v, x)`). `Array<T, N>` is an
    inline `Copy` aggregate (`1 <= N <= 65535`).
  - Parameter modes follow RFC 0007 REQ-010: a plain owner parameter (`s: String`)
    grants a shared read-only loan for the duration of the call; `inout b: T`
    grants an exclusive loan on a mutable whole binding; `take s: String` takes
    ownership and requires a `move` argument (`f(move s)`). A `View` or `Copy`
    argument passes as an immediate value/view (`inout` is only for mutable
    bindings, and `take` only for `Owner` parameters).
  - Views never have a lifetime annotation and never enter a storage slot or
    return slot: a `View` type is rejected in a `let` or parameter-field/array/
    variant/`Option` element annotation and in a function return type. A `View`
    value is usable only as a string literal in a `Str` position, an incoming
    `View` parameter passed to a `View` parameter, the immediate result of a
    core view producer (`as_str`, `sub_str`, `bytes`, `slice`) used directly as
    an argument of an enclosing call (including a nested view producer) or as a
    `print` argument, or a core view producer's `Str`/`Bytes` operand position.
    `print` accepts `Str` values in addition to string literals, `Int` and `Bool`
    and emits their exact UTF-8 bytes with the unchanged M1 write, newline and
    trap-write contract. Passing `as_str`/`sub_str`/`bytes`/`slice` to a view
    parameter keeps the underlying owner's loan alive through the outer call.
  - Moves and release: `move` transfers an existing live `Owner` binding (or
    `take` parameter); a fresh owner call result enters an owning destination
    directly. Moving a `Copy` value with `move` is rejected. Reading, moving or
    implicitly borrowing an owner while an exclusive loan or an overlapping
    conflicting loan is active is rejected, and a read loan forbids transfer or
    exclusive access through the end of the consuming call. Loans from view
    producers (`as_str`, `bytes`) extend through the enclosing consuming call.
  - Every live owner is released exactly once in reverse declaration order
    within each exited scope (innermost first), on ordinary fallthrough, on
    `return`, on `?` failure propagation, and on `break`/`continue`, after
    releasing innermost temporaries and moving any return value out first.
    Owners moved on some paths and live on others are released conditionally
    (live flag); reassignment releases the previous live value before
    installing the new one. `take` parameters release at the callee's exit
    unless moved onward; plain `Read`/`Exclusive` parameters never release.
    A runtime trap exits with status 70 without unwinding or releasing owners
    (REQ-003's explicit non-unwind rule).
  - Checked index and range conditions (`0 <= i < len` and
    `0 <= lo <= hi <= len`) run before address arithmetic and before UTF-8
    boundary checks. Runtime traps emit the existing M1 single-line trap
    format, write contract and exit status 70 with these exact cause strings
    at the stated primary token: `index out of bounds` (at `[` or `byte_at`;
    invalid range at `slice` or `sub_str`), `invalid text boundary` (at
    `sub_str`), `byte out of range` (at `push_byte`) and `allocation failed`
    (unrepresentable size or failed allocation at a constructor, `decode` or
    growth call).
  - UTF-8 decoding (`decode(b: Bytes) -> Result<String, Utf8Error>`) validates
    RFC 3629 UTF-8 strictly: it rejects overlong encodings, surrogate scalars
    `U+D800..=U+DFFF`, truncated sequences and values above `U+10FFFF`,
    returning `Utf8Error::InvalidSequence(i)` at the starting byte offset `i`
    of the first ill-formed sequence. `Utf8Error` is a built-in `Copy` closed
    variant with the single case `InvalidSequence(Int)` (tag 0, 8-byte tag plus
    8-byte payload, copy semantics and exhaustive `match` as for other closed
    variants). `sub_str` returns an unchecked-allocation `Str` view with no
    heap allocation.
  - Layout and ABI on Linux x86-64 follow `docs/design/m2/compiler.md`: `Str`,
    `Bytes`, `Slice<T>` are `{pointer, length}` (two 8-byte words, length in
    bytes for `Str`/`Bytes` and in elements for `Slice`); `String`,
    `ByteBuffer`, `Vec<T>` are `{pointer, initialized length, capacity}`
    (24 bytes, capacity in bytes for `String`/`ByteBuffer` and in elements for
    `Vec`, empty owners never allocate); `Array<T, N>` is inline `N * stride`
    bytes with 8-byte alignment. Views and owners inside `Copy`-only
    aggregates are forbidden (`Array`/`Slice`/`Vec` elements are `Copy` only;
    `Result` success/error arguments reject `View` types).
  - Text/container builtin names (`Str`, `String`, `Bytes`, `ByteBuffer`,
    `Utf8Error`, `Array`, `Slice`, `Vec`) are reserved in the type namespace of
    the M2 edition (`E1016` when declared as a `record` or `variant` name);
    core intrinsic function names cannot be redeclared as functions (`E1003`).
