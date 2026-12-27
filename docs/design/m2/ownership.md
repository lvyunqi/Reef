# M2 ownership, failure and core values

[Design 0004](../0004-m2-library-and-client.md) · Draft for review.
These choices narrow [draft RFC 0005](../../rfcs/0005-m2-memory-and-values.md)
to call-scoped loans. They require explicit transfer of an existing owner,
including assignment. A loan grants temporary access to a particular
binding. It never transfers the obligation to release the value.

## What belongs to whom

| Kind | Examples | Read | Store or return |
| --- | --- | --- | --- |
| Copy | `Int`, `Bool`, arrays of Copy elements, records and variants whose entire layout is Copy | Copy the value | Copy |
| Owner | `String`, `ByteBuffer`, `Vec<T>` and aggregates containing an owner | Share for a call or project a Copy field | Use a fresh value or move a whole live owner |
| View | `Str`, `Bytes`, `Slice<T>` | Literal, incoming view or immediate argument from a view producer | No local, field, element, payload or return slot |
| Result | `Result<T, E>` | Handle with `match`, propagate with `?` or forward | Function result and transient expression only |
| Unit | An effect-only call | May complete a unit context | No data slot |

`Option<T>` inherits the element's Copy or owner class. `T` in an
`Option` or result success slot is storable. `E` is a named, closed,
Copy variant. A result never satisfies Copy, even for a scalar payload.
A string literal in source has type `Str`, a UTF-8 view of static bytes.
Use `string_from("tea")` for independent storage. Every owner has exactly
one live place, which can be a compiler temporary during evaluation.

## Function boundaries

```text
fn size(s: String) -> Int {
    byte_len(as_str(s))
}

fn extend(inout b: ByteBuffer) {
    push_byte(inout b, 10);
}

fn consume(take s: String) -> Int {
    size(s)
}

fn example() {
    let label = string_from("tea");
    print(size(label));
    let mut b = buffer();
    extend(inout b);
    print(consume(move label));
}
```

| Formal | Actual | Duration and permission |
| --- | --- | --- |
| `x: Int` or another Copy type | `f(x)` | Evaluate once by value |
| `s: String` or another owner | `f(s)` | Shared until call completion. No mutation, transfer or escape. |
| `s: Str` or another view | `f(as_str(s))` | Read through the call, including evaluation of later arguments |
| `inout b: ByteBuffer` | `f(inout b)` | Exclusive access to a mutable binding. Reborrow only for a nested call. |
| `take s: String` | `f(move s)` | Consume on evaluation of that argument. A fresh owner can pass directly. |

An `inout` argument has to designate one whole mutable local or an
exclusive formal. A computed expression is never such a place.
An exclusive formal may also target a Copy type. A `take` formal requires
an owning type. A plain owning formal is a restricted read parameter.
An `inout` formal can be read or replaced but cannot be moved out. Replacement
leaves it initialized if the call returns. A nested reborrow prevents
direct access through its parent for the shorter loan. A temporary passed
by read remains alive through the entire call. A view producer transfers
its loan to the immediately enclosing call. Only the listed intrinsics
may produce views. There are no address values.

Evaluate arguments left to right. A loan starts as its argument is evaluated
and lasts through the call. Two reads of the same owner are legal. Given
`mix(a: Bytes, inout b: ByteBuffer)`, `mix(bytes(b), inout b)` conflicts
at the second argument. The inverse order conflicts at the read. Different
bindings are independent, even with the same spelling in a nested scope.
Treat projections as loans on their whole root. No partial moves, splitting
of fields, implicit cloning or runtime borrow checks.

### Transfers and control flow

Use `let t = move s;`, `return move t;` and `match move choice { ... }`
for an existing owned binding. The operand of `move` is a live local or
`take` parameter. A fresh constructor, owning call result or successful
`?` result can enter a destination directly. A borrowed owner cannot enter
an owning slot. Read-only projection of an owned field can supply a shared
call. Moving the field alone fails. A non-Copy variant is matched by
consuming it. The selected payload becomes an arm local and its obligation
ends with that arm unless moved onward.

| Operation | Required state | Normal successor |
| --- | --- | --- |
| Declare a binding | Initializer checked before introduction | Live |
| Read | Live, no conflicting exclusive loan | Live |
| Transfer | Live owner, no loans | Moved |
| Reassign | Mutable, no loan. Evaluate RHS before replacing. | Release old value if live, install new live value |
| Join | Include only predecessors reaching this point | All live gives live, all moved gives moved, otherwise maybe moved |
| Leave scope | No escaping loan | Release each remaining live obligation once |

A read or move from either moved state fails. A mutable binding can be
reinitialized after a conditional move. Lower its previous release with
a live flag only when incoming states differ. The same logic applies to
scope exit. A whole-binding assignment cannot also move or exclusively
borrow its own target in the RHS. It may read it before replacement.
Evaluate a short-circuit operand only on its taken edge. Iterate loop
entry states to a fixed point over entry, fallthrough and `continue`.
Merge `break` into the loop exit. A `while` also has the condition-false
exit. Type-check unreachable code without contributing unreachable states
to joins.

Release initialized locals in reverse declaration order within each exited
scope, innermost first. Reassignment keeps the binding's position. Release
temporaries in reverse evaluation order, initialized fields in reverse
declaration order and only the active payload of a variant. Move a return
value to the caller's slot first. `continue` and `break` clean only the
scopes they leave. A failed argument evaluation via `?` releases earlier
owned argument temporaries before surrounding locals. Transfer to the
callee occurs on entry, so an earlier evaluated `move` is already in a
temporary if a later argument exits.

For example, both outcomes of the first branch below reach the print.
Deleting the replacement assignment leaves a maybe-moved use at `size`.
If `flag` is false, replacement releases the previous owner. If it is
true, `consume` already owns the previous value.

```text
fn reset(flag: Bool) {
    let mut item = string_from("old");
    if flag {
        discard consume(move item);
    }
    item = string_from("new");
    print(size(item));
}
```

## Expected failure

```text
fn scaled(text: Str) -> Result<Int, quantity::ParseError> {
    let q = quantity::parse_quantity(text)?;
    Result::Ok(quantity::value(q) * 2)
}
```

This example belongs in a module importing `quantity`. `?` is postfix
and evaluates once. For `Result<T, E>`, `Ok(v)` continues with `v`.
`Err(e)` returns the same `e` in the enclosing function's failure case
after normal cleanup. The enclosing success type can differ. Error types
agree by identity. Use an explicit match to translate errors. No implicit
conversion, propagation of an option, exception handling or `?` in `main`.

A result-producing call can appear directly as a match subject, the operand
of `?`, or a forwarded result in an exactly matching return or tail. Groups
and value branches transmit this requirement. A match consumes the result
and binds each payload. Storage, `discard`, passing to `print` and ignoring
a returned result are errors. Handling an error may be as small as a
unit arm written explicitly. No claim is made that a handler is useful.
A constructor of the failure type alone does not propagate.

## Core operations

Names below are proposed compiler-known operations. `T` in element
positions is Copy. `s`, `b`, `a` and `v` denote values of the indicated
types. An index or size is always a nonnegative `Int` after validation.

| Form | Contract |
| --- | --- |
| `byte_len(s: Str) -> Int`, `byte_at(s: Str, i: Int) -> Int` | UTF-8 byte count and checked unsigned byte widened to `0..255`. No scalar indexing on text. |
| `string_from(s: Str) -> String`, `as_str(s: String) -> Str` | Copy bytes into an owner, or borrow its valid UTF-8 storage. No terminator in the logical length. |
| `buffer() -> ByteBuffer`, `push_byte(inout b: ByteBuffer, x: Int)` | Start empty. Check `0 <= x <= 255` before growth. Append exactly one byte. |
| `bytes(b: ByteBuffer) -> Bytes`, `decode(b: Bytes) -> Result<String, Utf8Error>` | Shared bytes. Validate before copying. Invalid input yields `Utf8Error::InvalidSequence(i)` at the first ill-formed sequence's starting byte. |
| `is_boundary(s: Str, i: Int) -> Bool` | False outside `0..=byte_len(s)`. True at 0, end, or a UTF-8 scalar start. |
| `sub_str(s: Str, lo: Int, hi: Int) -> Str` | Checked half-open UTF-8 view. Both endpoints are scalar boundaries. |
| `[x, y]`, `Array<T, N>` | Homogeneous nonempty array. Literal length `1..=65535`. Each element evaluated once in order. |
| `let mut v: Vec<Int> = Vec::new();`, `push(inout v, x)` | Context supplies element type. Append one matching value. No automatic capacity shrink. |
| `slice(a, lo, hi) -> Slice<T>` | Call-scoped half-open view on Array, Vec or Slice. A nested slice uses its own length. |
| `len(a) -> Int`, `a[i]` | Array, Vec, Slice or Bytes. Checked read of a Copy element. Bytes produce Int. |
| `print(...)` | Accept `Int`, `Bool` or `Str`. Evaluate left to right, retain views through output and preserve M1 byte order, newline and write rules. |

`Utf8Error` is a built-in public Copy variant with one case,
`InvalidSequence(Int)`. A future case addition follows the same
exhaustiveness rules as any other variant. `Array` and `Slice` support
only Copy elements. `Vec` owns its backing storage even when empty.

No element assignment or pointer arithmetic. Check the mathematical
conditions `0 <= i < len` and `0 <= lo <= hi <= len` before address
arithmetic. In M2 source spell each pair as comparisons joined by `&&`.
At `"a量"` byte offsets
0, 1 and 4 are boundaries. Offsets 2 and 3 are valid byte reads and invalid
text boundaries. Empty slices at either endpoint are valid. Embedded NUL
has no special meaning. Decoding rejects overlong encodings, surrogate
values, truncated sequences and values past U+10FFFF. The contract covers
Unicode scalar boundaries, with no normalization or grapheme segmentation.

## Failures outside Result

Keep M1 checked arithmetic and trap formatting. For M2, extend the causes
below. Emit one line using the M1 path escaping and write contract, exit
70 and perform no unwinding. User code cannot catch these failures.

| Cause | Check and primary token |
| --- | --- |
| `index out of bounds` | Invalid index at `[` or `byte_at`. Invalid range at `slice` or `sub_str`. Check range before UTF-8 boundaries. |
| `invalid text boundary` | In-range non-boundary at `sub_str` |
| `byte out of range` | Value outside 0 through 255 at `push_byte` |
| `allocation failed` | Unrepresentable size or failed allocation at constructor, `decode` or growth call |

Length and capacity fit signed 64 bits. Check addition, multiplication
by element size and growth before allocating. Empty containers use no
allocation. On successful growth publish the new handle and release the
old backing store once. On failure the old handle remains valid until
termination. Test allocator failure through a compiler test harness.
Operating-system process termination and stack exhaustion are outside the
language trap guarantee. A trap is distinct from an ordinary `Err` exit.
