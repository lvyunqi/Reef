# Integer model and checked arithmetic

Normative requirements in this document use identifiers `REQ-050` to
`REQ-059`.

## Representation

**REQ-050.** `Int` is a signed 64-bit two's-complement integer. Its values
range from `-9223372036854775808` (`-2^63`) to `9223372036854775807`
(`2^63 - 1`). The representation is a language-level guarantee of M1 on
64-bit targets; the only supported target is Linux x86-64.

**REQ-051.** Every arithmetic operator is checked. `+`, `-`, `*`, unary `-`,
`/`, and `%` MUST produce a value that is mathematically defined within the
`Int` range. They MUST NOT wrap, saturate, or discard high bits to hide an
out-of-range result. (Integer division and remainder truncate towards zero as
defined in REQ-054 and REQ-055; that is the defined quotient, not an overflow.)
If the mathematical result is outside the `Int` range, the program traps as
described in REQ-056.

**REQ-052.** Unary `-x` yields the negation of `x`. It traps when `x` is
`-9223372036854775808`, the only value whose negation is not representable.

**REQ-053.** `a + b` yields the sum of `a` and `b`, and traps if the sum is
outside the `Int` range. `a - b` yields the difference, and traps if the
difference is outside the `Int` range. `a * b` yields the product, and traps
if the product is outside the `Int` range. Addition and multiplication are
commutative in their result; subtraction is not (its operands are ordered).
Each is evaluated as described in [grammar.md](grammar.md) `REQ-016`.

**REQ-054.** `a / b` is truncating division towards zero: the quotient `q`
satisfies `a = q * b + r` where `r` has the sign of `a` and `|r| < |b|`.
`b` MUST NOT be zero: division by zero traps with cause `division by zero`.
The only other trapping case is `a = -9223372036854775808` and `b = -1`, whose
quotient is not representable; it traps with cause `integer overflow`. A
successful division never overflows.

**REQ-055.** `a % b` is the remainder associated with truncating division:
`a - (a / b) * b`, so it has the sign of `a` (or is zero). `b` MUST NOT be
zero: a zero divisor traps with cause `division by zero`. `-9223372036854775808 % -1`
traps with cause `integer overflow`. A successful remainder never overflows.

**REQ-056.** A trap is a defined failure of the program at run time. When a
trap occurs, the program MUST attempt to write exactly one diagnostic line to
standard error and MUST exit with status 70. The line has the form

```text
error: runtime trap: <cause> at <file>:<line>:<column>
```

where `<cause>` is `integer overflow` or `division by zero`, and
`<file>:<line>:<column>` is the source location of the operator that trapped
(the operator token for binary operators, the `-` token for unary minus), with
`<file>` the path string given to `reef build`, escaped as [diagnostics.md](diagnostics.md)
`REQ-090` describes. The line ends with a single line feed. Nothing else is written to standard error by the trap.
The write follows the bytes-and-order contract of [io.md](io.md) `REQ-064`:
when standard error accepts the bytes, the line appears in full; a partial
write is retried, and a write that cannot make progress (a closed pipe, a
full device, or an error other than interruption or a retryable condition)
ends the attempt, after which the prefix already accepted remains and any
bytes not accepted are not written. The exit status is 70 in every case,
including when the line cannot be written at all.
Output already written by earlier `print` statements is not removed. The
process MUST NOT return from the trap.

**REQ-057.** Evaluation order is left to right and is observable through
traps and printing. For `a OP b`, `a` is evaluated completely, then `b`, then
the operator is applied. In `f() + g() * h()`, `f` runs first, then `g`, then
`h`, and the multiply result is added to the result of `f`. For `&&` and
`||` the right operand is evaluated only when the left operand does not
determine the result. Because `print` writes immediately, the order of printed
output MUST follow evaluation order.

**REQ-058.** There is no unchecked mode, no wrapping operator, and no way to
catch, recover from, or inspect a trap from a Reef program. After a trap the
program's observable state is the output written before the trap, the
diagnostic line, and exit status 70.

**REQ-059.** `==`, `!=`, `<`, `<=`, `>`, `>=` compare `Int` values by their
mathematical value and never trap. `==` and `!=` on `Bool` compare `true` and
`false`. Comparison operators have type `Bool` (REQ-021).
