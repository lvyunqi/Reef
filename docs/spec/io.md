# Input and output

Normative requirements in this document use identifiers `REQ-060` to
`REQ-066`.

## `print`

**REQ-060.** `print` is a builtin statement-like call. Its arguments are a
comma-separated, possibly empty list of expressions. Each argument MUST be one
of: a string literal, an `Int` expression, or a `Bool` expression. A `print`
argument is checked as follows, left to right: an argument that is itself a
`print` call is error `E1111` at its `print` keyword; an argument whose type is
unit (for example a call to a function with no return type, or a parenthesised
call to one) is error `E1105` at the start of the argument; a string literal is
accepted; any other argument whose type is neither `Int` nor `Bool` is error
`E1108` at the start of the argument. A string literal used anywhere other
than directly as an argument of `print` is error `E1109` at the literal; a
parenthesised string is not "directly" an argument, so `print(("x"))` is
`E1109` at the string. A variable of a non-string type is an ordinary
expression and is accepted when its type is `Int` or `Bool`. Under the
M2 edition a record value is the remaining case of "neither a string
literal, an `Int`, nor a `Bool`": `print(record_value)` is `E1108`
at the start of the argument, and records have no automatic printing
(RFC 0006 [`REQ-001`](../rfcs/0006-m2-records-variants-matching.md)).

**REQ-061.** `print` evaluates its arguments from left to right. A string
literal is not evaluated; it contributes its text. Each `Int` argument is
converted to its decimal representation with an optional leading `-` and no
leading zeros except for the value zero itself (`0`). Each `Bool` argument
contributes `true` or `false` in lowercase. The written text is the
concatenation of the contributions in argument order, followed by exactly one
line feed (U+000A). The line is then written to standard output, and `print`
has type unit. A `print` whose line is written without error returns once the
line has been handed to the operating system; `print` also returns normally
when the operating system refuses part of the line, as `REQ-064` describes.

`print` is not a value: it may appear only as a statement, as the tail of
a block whose expected type is unit, or as the tail of a block whose value is
discarded (REQ-027). It is not a function declaration and cannot be shadowed
or redeclared (`E1003` if declared as a function name).

## Standard output details

**REQ-062.** With no arguments, `print()` writes a single line feed. Strings
may contain any character, including embedded line feeds, tabs, and NUL
characters; they are written as their bytes.

**REQ-063.** Output is written to file descriptor 1. The program writes
nothing except what `print` statements produce, and writes no other bytes to
standard output. `reef build` itself writes nothing to standard output in
successful builds; its diagnostics go to standard error.

**REQ-064.** M1 does not require output from a trapped program to be flushed
by a buffering layer: `print` writes its line to file descriptor 1 before it
returns, so bytes already written before a trap are visible on a terminal or
in a pipe in the usual way. The contract is the bytes and their order, not a
single system call: a line MAY be written with more than one write operation,
and a line longer than the print buffer is written in chunks.

The bytes of a line are grouped into chunks by the print buffer, and a chunk
is the unit that is written and that can fail. A retry re-issues only the
bytes of its chunk the operating system has not yet accepted, and those bytes
are contiguous from that point on. If the operating system accepts only part
of a write, the compiler's runtime retries the remaining bytes of that chunk;
when the retries succeed, the logical output MUST still be the complete line.
The complete-line guarantee applies only to a line whose chunks all ultimately
succeed, and it is a statement about the bytes of each chunk, not about the
number of write operations: an implementation MAY issue such a line as one
write or as several.

A failed chunk does not fail the program. A write fails when it makes no
progress: it returns zero bytes, or it returns an error other than
interruption or a retryable condition. A chunk is also abandoned when the
runtime must wait for the descriptor to accept bytes and that wait itself
fails with an error other than interruption; an interrupted wait is not a
failure, and the chunk is still pending after it. In each of these cases the
attempt to write that chunk ends without a diagnostic and the program
continues: the bytes of that chunk which were not accepted are dropped, and
nothing is written on their behalf later. The later chunks of the same line
are still attempted, and so are the later `print` statements. The bytes
accepted before the failure remain, and no later write is suppressed.

The newline belongs to the chunk that holds it, so a failed chunk takes an
unaccepted newline with it and it is not written separately afterwards. When
the newline lies in a chunk the runtime has not tried yet, that chunk is
attempted as usual. What reaches the descriptor is therefore the accepted
bytes of every chunk that could be written, in order, with a failed chunk
contributing only the prefix that was accepted before the error. When a
middle chunk fails that way the line loses the bytes of that chunk only, so
the loss is a gap in the middle of the line and not a truncation at its end;
where the gap falls depends on the print buffer size. M1 makes no guarantee
about interleaving with other processes that share the same file descriptor.

## Exit status

**REQ-065.** A program whose `main` function completes normally exits with
status 0. A program that traps exits with status 70
([arithmetic.md](arithmetic.md) `REQ-056`). M1 defines no other exit status of
a compiled program.

## Strings are not values

**REQ-066.** There is no string type in M1. String literals exist only to be
printed, and cannot be bound, passed to user functions, compared, or
concatenated. This keeps the slice to one value type plus `Bool` and removes
any question of ownership or lifetime for text.
