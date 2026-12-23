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
expression and is accepted when its type is `Int` or `Bool`.

**REQ-061.** `print` evaluates its arguments from left to right. A string
literal is not evaluated; it contributes its text. Each `Int` argument is
converted to its decimal representation with an optional leading `-` and no
leading zeros except for the value zero itself (`0`). Each `Bool` argument
contributes `true` or `false` in lowercase. The written text is the
concatenation of the contributions in argument order, followed by exactly one
line feed (U+000A). The line is then written to standard output. `print` has
type unit and returns after the line has been written.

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

If the operating system accepts only part of a write, the compiler's runtime
retries the remaining bytes of that chunk; when the retries succeed, the
logical output MUST still be the complete line. The complete-line guarantee
applies only to a write that ultimately succeeds: if a write cannot make
progress — it returns zero bytes, or an error other than interruption or a
retryable condition — the attempt to write that chunk ends without a
diagnostic and the program continues: the bytes of that chunk which were not
accepted are dropped, while the rest of the line (later chunks of the same
`print`, the newline, and later `print` statements) is still attempted. A
failed write therefore truncates the line at the boundary of the internal
chunk that could not be written, and the exact boundary depends on the print
buffer size; the bytes accepted before the failure remain, and no later
write is suppressed. M1 makes no guarantee about interleaving with other
processes that share the same file descriptor.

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
