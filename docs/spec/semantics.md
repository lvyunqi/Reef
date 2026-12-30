# Semantics

Normative requirements in this document use identifiers `REQ-020` to
`REQ-039`, and `REQ-042`. Arithmetic, printing, and diagnostics are specified
in their own documents; this document defines the type system, names, bindings,
control flow, and functions. These requirements describe the M1 edition.
Under `--edition=m2`, RFC 0006
([`REQ-001`](../rfcs/0006-m2-records-variants-matching.md),
[`REQ-006`](../rfcs/0006-m2-records-variants-matching.md) and
[`REQ-007`](../rfcs/0006-m2-records-variants-matching.md)) adds nominal record
types with named construction, field projection, left-to-right field
evaluation and value copying alongside these rules, and RFC 0006
([`REQ-002`](../rfcs/0006-m2-records-variants-matching.md) to
[`REQ-005`](../rfcs/0006-m2-records-variants-matching.md)) adds nominal closed
variants, built-in `Option<T>` and exhaustive `match` expressions; the M2 record rules and
their codes are stated in [diagnostics.md](diagnostics.md).

## Types

**REQ-020.** M1 has exactly three types: `Int`, `Bool`, and unit. `Int` and
`Bool` are written in annotations; unit is the type of a block or statement
that produces no value and has no source-level name. In diagnostic messages
the unit type is written `()`. There are no implicit conversions between
types, no subtyping, and no user-defined types. String literals are not values
and have no type: a string literal that is a direct argument of `print` is
accepted by the argument checker as text and never becomes a typed value,
while a string literal anywhere else in an expression that reaches the type
checker is error `E1109` (REQ-021).

**REQ-021.** Every typed expression has exactly one type, determined from its
operands and the declarations it names; a string literal is the one expression
form that has no type, and it is valid only directly as a `print` argument
(REQ-020). Each operator requires its operands to have specific types:

| Form | Required operand types | Result type |
| --- | --- | --- |
| `a + b`, `a - b`, `a * b`, `a / b`, `a % b` | `Int`, `Int` | `Int` |
| `-a` | `Int` | `Int` |
| `a == b`, `a != b` | both `Int`, or both `Bool` | `Bool` |
| `a < b`, `a <= b`, `a > b`, `a >= b` | `Int`, `Int` | `Bool` |
| `a && b`, `a || b` | `Bool`, `Bool` | `Bool` |
| `!a` | `Bool` | `Bool` |

Both operands of an operator are checked first, left operand first. If either
operand has a type the operator does not accept, the error is `E1104`,
reported at the operator token (for a unary operator, at that operator). For a
binary operator both operand types appear in the message, even when only one
of them is wrong. A `print` expression in operand position is error `E1111`
at the `print` keyword, and a string literal in operand position is error
`E1109` at the literal.

**REQ-022.** `true` and `false` have type `Bool`. An integer literal has type
`Int` and denotes the mathematical value written in the source; see
[lexical.md](lexical.md) `REQ-007` for its range and
[arithmetic.md](arithmetic.md) for the representation.

**REQ-023.** A `let` statement has the form `let [mut] NAME [: TYPE] = expr;`.
The initializer is resolved and type checked in the scope as it exists before
the statement: the new binding is not visible inside its own initializer, so
`let x = x;` is `E1001` unless an outer `x` is already visible, in which
case the initializer reads the old binding, or a function `x` is declared, in
which case the name is a function used as a value (`E1008`, REQ-025). The
initializer is type checked first. If it is a `print` expression the error
is `E1111` at the `print` keyword; if it has type unit the error is `E1105` at
the start of the initializer; a string literal is `E1109` at the literal. If a
type annotation is present, the initializer's type MUST equal it; otherwise
the error is `E1101` at the start of the initializer. Without an annotation
the binding takes the initializer's type. A binding without `mut` is
immutable; a `mut` binding may be reassigned (REQ-026). The initializer is
always evaluated exactly once, in order with the surrounding statements. `let`
has no uninitialised or deferred form.

**REQ-024.** Names are resolved through the lexical scopes that enclose their
use. A function's parameter list and body form a scope; each block introduces
a nested scope. A `let` binding is visible from the statement after its
declaration to the end of its block, including the tail expression; its
initializer is checked before the binding exists (REQ-023). A `let` MAY shadow an
outer binding or an earlier binding in the same block; from that point the name
denotes the newest binding, and assignment updates the newest binding. A
parameter is an immutable binding; a `let` in the function body MAY shadow it.
Variable names and function names live in separate namespaces: a name not
followed by `(` MUST denote a variable, and a name followed by `(` MUST denote
a function.

**REQ-025.** A variable name that has no visible binding is error `E1001`,
reported at the name, except that a variable expression that names a declared
function is error `E1008` at the name. This rule covers a name read as a
variable (not followed by `(`) and the target of an assignment; for an
assignment target that names a declared function, REQ-026 states that the
error is `E1008` at the name as well. A call whose callee is the name of a
visible variable is error `E1007` at the callee name, but only when no
function of that name is declared: a declared function wins over a variable
of the same name (REQ-024). A call whose callee is neither a declared function
nor a visible variable is error `E1002` at the callee name. Variables MUST be
bound before use; there are no forward references between locals. Functions
MAY be called before their declaration (REQ-037).

**REQ-026.** Assignment has the form `NAME = expr;`. The target is the newest
visible binding named `NAME`. If no binding is visible, the error is `E1001`
at the name when `NAME` is not a declared function, and `E1008` at the name
when it is a declared function. If the target binding is not mutable (a plain
`let` or a parameter), the error is `E1106` at the name. The right-hand
expression is then type checked against the binding's type: a `print`
expression is `E1111` at the `print` keyword, a unit expression is `E1105` at
the start of the expression, a string literal is `E1109` at the literal, and
any other mismatch is `E1101` at the start of the expression. The right-hand
side is evaluated, then stored in the binding. Assignment has type unit and
produces no value.

**REQ-027.** A block `{ ... }` introduces a scope. Its value is the value of
its tail expression if it has one; otherwise its value is unit. Bindings
declared in a block cease to exist at its closing brace. A bare block used as
a statement is simply a nested scope, and its value is discarded.

A block whose value is discarded — the body of `if`, `while`, or `loop`, a
bare block statement, or a function body that cannot complete normally
(REQ-036) — accepts any tail expression, including `print(...)` and a value
of type `Int` or `Bool`: the value is computed and dropped, and the
expression is still checked for its own errors (name resolution, argument
types, and so on). This is the "discarded" context and is distinct from an
expected type of unit. A tail of a function body that can complete normally
is checked against the declared return type instead (REQ-032).

**REQ-028.** `if expr block [else if expr block ...] [else block]` evaluates
its condition first. The condition MUST have type `Bool`; a condition of type
`Int` or unit is error `E1102`, reported at the start of the condition
expression, and a `print` expression used as a condition is error `E1111` at
the `print` keyword. If the condition is `true`, the corresponding block
executes and the remaining branches are not evaluated; otherwise the next
`else if` condition is evaluated in order, or the `else` block executes if
present. An `if` without a matching `else` does nothing when every condition is
`false`. `if` is a statement and has type unit; it cannot be used where a
value is expected.

**REQ-029.** `while expr block` evaluates the condition before each iteration.
The condition MUST have type `Bool`, with the same errors as an `if`
condition. If it is `true`, the block executes; otherwise the statement
completes. The condition is evaluated again only when an iteration reaches
the end of the block or executes `continue`. A `break` or `return` inside
the block leaves the loop without re-evaluating the condition, so when a
loop ends because the condition is false the condition was evaluated one
more time than the number of iterations that ran.

**REQ-030.** `loop block` executes its block repeatedly. It completes only
through `break`, `return`, or a runtime trap; see [arithmetic.md](arithmetic.md)
for traps. There is no `loop` condition.

**REQ-031.** `return;` exits the enclosing function with unit. `return expr;`
evaluates `expr` and exits the enclosing function with its value. The value
MUST match the function's declared return type, and `return;` is valid only in
a function whose return type is unit; a bare `return;` in a function with a
non-unit return type is error `E1107` at the `return` keyword. For `return expr;`
the expression is checked against the declared return type: a `print`
expression is `E1111` at the `print` keyword, a unit expression is `E1105` at
the start of the expression, a string literal is `E1109` at the literal, and
any other mismatch is `E1101` at the start of the expression. A mismatched
expression is not evaluated.

**REQ-032.** A function declaration `fn NAME(params) [-> TYPE] block` has the
following rules.

- Its name MUST be unique among functions; a second declaration is error
  `E1003` at the second name. `print` is not a user function; declaring a
  function named `print` is error `E1003` at that name.
- Parameter names MUST be unique within the declaration; a duplicate is error
  `E1004` at the second occurrence.
- Each parameter MUST have an explicit type annotation of `Int` or `Bool`, and
  is immutable.
- Functions are declared only at top level. A `fn` inside a block is error
  `E0203` at the `fn` keyword.
- The declared return type is `TYPE`, or unit when `->` is omitted.
- The body MUST be a block. The block's value is its tail expression's value
  if it has a tail, and unit otherwise. If the body can complete normally
  (REQ-036), its value MUST equal the declared return type. With a tail
  expression the mismatch is error `E1101` at the start of the tail
  expression; a `print` tail in a non-unit function is `E1111` at the `print`
  keyword and a unit tail is `E1105` at the start of the tail expression.
  When there is no tail expression and the declared return type is not unit,
  the error is `E1107` at the function name. A body that cannot complete
  normally is compatible with any declared return type. For example, a
  function declared `-> Int` may end in `return 1;`, or in an `if`/`else`
  where both branches return, or in a `loop` with no `break`.
- `return expr;` is checked against the declared return type (REQ-031), not
  against the tail type.

The body is type checked with the parameters in scope and the declared return
type as the expected type of `return`. Function bodies may call any declared
function, including themselves and functions declared later in the file.

**REQ-033.** A call expression `NAME(arg1, ..., argN)` resolves `NAME` among
the declared functions (REQ-025). The number of arguments MUST equal the number
of parameters; otherwise error `E1103`, reported at the callee name. Each
argument is checked left to right against the corresponding parameter type.
A `print` argument is `E1111` at the `print` keyword; a unit argument is
`E1105` at the start of the argument; a string literal argument is `E1109` at
the literal; any other mismatch is `E1101` at the start of the argument. The
first argument error ends the build. Arguments are evaluated left to right
before the call; the call then transfers control to the callee and the
callee's return value becomes the value of the call expression. All functions
are visible in every function body regardless of declaration order; direct
and mutual recursion are allowed. A call used as an expression statement
discards its result; a call to a function with return type `T` used as a
statement is still valid. A call to a function with return type unit used
where a value is required is reported by the rule for that position: a
condition is `E1102` (REQ-028, REQ-029), an operator operand is `E1104`
(REQ-021), and any other value position — an argument, a `let` initializer,
an assignment, a `return` operand, or a non-unit tail — is `E1105` at the
start of the expression as written: the position of the outermost token of
the operand, including any parentheses around the call, as for every other
expression-level diagnostic. A `print` call in such a position is `E1111`
at the `print` keyword, even when it is parenthesised.

**REQ-034.** Every program MUST declare exactly one function named `main`;
if there is none the error is `E1005` reported at line 1, column 1. `main`
MUST take no parameters and MUST NOT declare a return type; otherwise error
`E1006` is reported at the `main` name. `main` has unit return type. When
`main` completes normally the process exits with status 0. A runtime trap ends
the process with status 70 and a diagnostic on standard error
([arithmetic.md](arithmetic.md), `REQ-056`).

**REQ-035.** `break;` exits the innermost enclosing `while` or `loop`
statement; `continue;` skips the rest of the current iteration of the
innermost enclosing `while` or `loop` statement. For `while`, `continue`
transfers control to the condition; for `loop`, it transfers control to the
start of the next iteration. A `break` or `continue` with no enclosing loop is
error `E1110`, reported at the keyword. Both are statements with type unit and
are valid only in statement position. A `break` or `continue` inside a
function body never targets a loop outside that function, because functions
cannot be nested.

**REQ-036.** Statements execute in source order. Statements after a statement
whose evaluation never completes normally are unreachable; they are still
subject to every static rule, including name resolution and typing, and M1
reports no unreachable-code diagnostic. A statement never completes normally
if it is `return`, `break`, or `continue`; an `if` with an `else` all of whose
blocks never complete normally; a `loop` with no reachable `break` targeting
it (reachability is computed along the statement sequence, so a `break`
after an earlier `return` in the same block does not count); a block that
never completes normally; or any statement after an earlier statement that
never completes normally in the same block. M1 performs no
constant folding: `if true { return 1 } else { return 2 }` never completes
normally, because both its branches never complete normally; the rule for
`if` is purely syntactic and does not look at the condition. An `if` without
`else` always completes normally.

**REQ-037.** Top-level function declarations are mutually visible in any
order; a function may be called before its declaration and may call itself.
Declaration order has no effect on evaluation. There is no `extern`
declaration, no overloading, and no variable-argument user function.

**REQ-038.** Type inference is local to a `let`: the declared type of a binding
is either its annotation or the static type of its initializer. There is no
unification and no inference that flows from later uses back to a binding.

**REQ-039.** The only names that are predefined are the keywords and the
builtin `print` ([io.md](io.md)). `print` is not a function declaration, but it
is called with the same syntax and may not be redeclared or shadowed.

**REQ-042.** A function declaration has at most 1024 parameters. A declaration
with more is error `E0205` at the name of the first parameter past the limit.
