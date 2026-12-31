# Grammar

Normative requirements in this document use identifiers `REQ-010` to
`REQ-019`, and `REQ-041`. Terminals are written in quotes or in `UPPER_CASE`;
`{ x }` means
zero or more, `[ x ]` means optional, `( x )` groups, and `|` separates
alternatives. Whitespace and comments are ignored between tokens except where
stated.

## Program structure

```ebnf
program    = { function } ;
function   = "fn" IDENT "(" [ param { "," param } ] ")" [ "->" type ] block ;
param      = IDENT ":" type ;
type       = "Int" | "Bool" ;
block      = "{" { statement } [ tail ] "}" ;
```

Under `--edition=m2`, a function may declare one bounded type parameter before
its parameter list (`docs/design/m2/language.md` and RFC 0006 step 10 decision):

```ebnf
m2_function = "fn" IDENT [ "<" IDENT ":" "Copy" ">" ] "(" [ param { "," param } ] ")" [ "->" type ] block ;
```

More than one type parameter, a bound other than `Copy`, or an explicit type
argument list on a call (`name<T>(...)`) is `E0201`. A type parameter name must
not be `Int`, `Bool`, `_`, `Copy`, `Option` or `Result`, nor the name of any
`record` or `variant` declared in the file (`E0201` at the type parameter
name), because written types share those spellings. Type parameters `T` are
written as `T` or `Option<T>` in parameter types and as `T` or `Option<T>` (or a
concrete type) in the return type; calls infer `T` from arguments only.
**REQ-010.** A program is a sequence of zero or more function definitions.
Functions are declared at top level only; nested functions are not part of M1
and are rejected with `E0203` at the `fn` keyword. A program that defines no
`main` function — including the empty source file — is rejected at
declaration checks with `E1005` ([semantics.md](semantics.md) `REQ-034`).

**REQ-011.** The names `Reef`, `REEF`, `reef` are not special. The entry point
is the function named `main`. Every program MUST define exactly one `main`
function; see [semantics.md](semantics.md) `REQ-034`.

## Statements

```ebnf
statement  = let_stmt | assign_stmt | if_stmt | while_stmt | loop_stmt
           | return_stmt | break_stmt | continue_stmt | expr_stmt | block ;
let_stmt   = "let" [ "mut" ] IDENT [ ":" type ] "=" expr ";" ;
assign_stmt = IDENT "=" expr ";" ;
if_stmt    = "if" expr block { "else" "if" expr block } [ "else" block ] ;
while_stmt = "while" expr block ;
loop_stmt  = "loop" block ;
return_stmt = "return" [ expr ] ";" ;
break_stmt = "break" ";" ;
continue_stmt = "continue" ";" ;
expr_stmt  = expr ";" ;
tail       = expr ;
```

**REQ-012.** `let`, `return`, `break`, and `continue` statements end with a
semicolon. A semicolon directly before the closing `}` of a block MAY be
omitted for `return`, `break`, and `continue`; it MUST NOT be omitted for
`let`. The EBNF above writes the semicolon as required; read `return_stmt`,
`break_stmt`, and `continue_stmt` with this omission allowed before `}`.
For example `if n < 2 { return n }` is well formed, and so is
`if n < 2 { return n; }`.

**REQ-013.** Assignment is recognised by an identifier followed by `=`. It is
a statement, not an expression; where the grammar expects an expression, an
`=` that follows one is a syntax error `E0201` at the `=`. Assignment to a
parameter or an immutable binding is not a syntax error; it is reported by the
type checker (`E1106`). An `=` that is not part of `==`, `!=`, `<=`, or
`>=` is `E0201` at the `=` unless it is an assignment target as above or the
separator of a `let` binding's initializer (`let x: Int = 1;`, where the
token before `=` may be the type name `Int` or `Bool`). In particular
`(x) = 1;` and `1 = 2;` are `E0201`.

**REQ-014.** An expression statement consists of a call to a user function
or to `print` that is not wrapped in parentheses, followed by a semicolon.
Any other expression statement is a syntax error `E0202`—including a
parenthesised call such as `(print(1));` and a string
literal statement like `"x";`, which is rejected by the parser before the
string rule of REQ-018 is reached. In particular `1 + 2;` is not a statement
in M1, and parentheses do not make a non-call expression a statement. A
`print(...)` or user function call MAY also be the tail expression of a block
(REQ-019); parentheses around that tail are transparent to it
([semantics.md](semantics.md) `REQ-027`).

Examples:

```reef
fn main() {
    let mut i = 0;
    while i < 3 {
        print(i);
        i = i + 1;
    }
    let n = double(21);
    print("n = ", n);
}
```

## Expressions

```ebnf
expr       = logic_or ;
logic_or   = logic_and { "||" logic_and } ;
logic_and  = comparison { "&&" comparison } ;
comparison = additive { ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) additive } ;
additive   = multiplicative { ( "+" | "-" ) multiplicative } ;
multiplicative = unary { ( "*" | "/" | "%" ) unary } ;
unary      = ( "-" | "!" ) unary | primary ;
primary    = INT | "true" | "false" | STRING
           | IDENT [ "(" [ expr { "," expr } ] ")" ]
           | "print" "(" [ expr { "," expr } ] ")"
           | "(" expr ")" ;
```

`print` is a keyword, not an `IDENT`, so its call form is written out in
`primary`. The form parses anywhere an expression is expected, but the type
checker accepts it only as a statement, as the tail of a block whose expected
type is unit, or as the tail of a block whose value is discarded; in any
other position it is error `E1111` ([io.md](io.md) `REQ-060`,
[semantics.md](semantics.md) `REQ-027`).

**REQ-015.** Operator precedence from highest to lowest is: unary `-` and `!`;
`*`, `/`, `%`; `+`, `-`; `==`, `!=`, `<`, `<=`, `>`, `>=`; `&&`; `||`.
Binary operators of the same precedence are left-associative. Parentheses
group. Precedence is summarised in the table below.

| Level | Operators | Associativity |
| --- | --- | --- |
| 1 (highest) | unary `-` `!` | prefix |
| 2 | `*` `/` `%` | left |
| 3 | `+` `-` | left |
| 4 | `==` `!=` `<` `<=` `>` `>=` | left |
| 5 | `&&` | left |
| 6 (lowest) | `\|\|` | left |

**REQ-016.** `&&` and `||` evaluate their left operand first. The right
operand is evaluated only when the left operand does not already determine the
result: `false && e` and `true || e` do not evaluate `e`. All other binary
operators evaluate the left operand, then the right operand. Function
arguments and `print` arguments are evaluated left to right. When operands
nest, the evaluation order is left to right, depth first.

**REQ-017.** A call is an identifier followed by a parenthesised, possibly
empty, argument list. Calls to functions declared later in the file are
allowed. There are no lambdas, no method calls, and no first-class functions.
Names that are not followed by `(` denote values.

**REQ-018.** `true` and `false` are booleans. A string literal is valid only
as a direct argument of `print`: a string literal that is a direct `print`
argument is accepted as text and does not need a type, while in any other
expression that reaches the type checker it is an error `E1109` (a
parenthesised string, such as `print(("x"))`, is not a direct argument). A
string-literal statement is rejected earlier by the parser as `E0202`
(REQ-014), because the parser stops before name resolution and typing. There
are no other literal forms in M1.

**REQ-019.** If a block contains a tail expression, that expression is the
block's value. It is written without a trailing semicolon and must be the last
item before `}`. `if`, `while`, and `loop` used as a statement have unit
value; they are not expressions and cannot be used as a tail. A call to a
user function MAY be the tail expression; its value must match the block's
expected type. `print(...)` is a call form with unit value and is valid as
a tail where the block's expected type is unit or where the block's value is
discarded (REQ-027). Parentheses around a tail expression are transparent to
these rules. An empty block has unit value.

**REQ-041.** Nesting is bounded so that the compiler's own recursion stays
finite. The nesting depth of a program is the height of its syntax tree: the
number of levels on the longest path from a block to a leaf. The components
of the height are defined separately from the diagnostic position:

- A block is one level. Inside a block, an expression position (a `let`
  initializer, a condition, a `return` operand, an argument, a statement
  expression, or a block tail) is one more level; a leaf in that position
  (an integer, `true` or `false`, or a name) adds no height of its own once it
  occupies the position.
- A parenthesised group, a prefix operator, a call that has at least one
  argument, and a binary operator each add one level above the expression
  they wrap. A call with no arguments adds none. So the left-associative
  chain `a + b + c` counts two levels above its operands.
- The compiler accepts a program that reaches 512 levels, and reports `E0204`
  at the first token that would open the 513th; which token that is depends on
  the construct that introduces the level, as listed below.

In `let x = true;` inside a function body, the block is level 1, the
initializer position is level 2, and the leaf `true` is at level 2. In
`let x = (((true)));` the block is level 1, the initializer is level 2, each
parenthesis adds one level, and the leaf sits inside them: 510 parentheses
(levels 2..511 for the groups, leaf at 512) are accepted, and the 511th
parenthesis opens level 513 and is rejected.

The bound counts the shape of the tree rather than the order of parsing: a
tall subexpression keeps its levels when an enclosing group or operator wraps
it, and a completed operand does not count against a later operand of the same
chain.

`E0204` is attributed to the token that would open the level past the bound,
which depends on the construct that introduces that level:

- a block: the `{` of the block that would be the 513th block;
- a parenthesised group: its `(` (not the first token inside it); the help
  names simplifying the expression, even when the first token inside is a
  leaf;
- a prefix operator: the operator token;
- a binary fold: the operator token of the fold that would form the 513th
  level (for a left-associative chain, the operator that makes the tree root
  too tall);
- a call or argument expression that is itself too deep: the first token of
  the expression or argument that would open the level (for nested calls, the
  leaf or the inner argument that sits at the bound).

The help depends on the shape the bound refuses: an expression with levels of
its own (a parenthesised group, a prefix operator, a binary operator, or a call
with arguments) is told to simplify or split it into `let` bindings, while a
leaf under open blocks (such as a literal after a full block stack) is told how
many blocks to remove, because no edit inside the leaf reduces its depth.

The number of blocks help names counts only what the rejected level
itself needs: it is one more than the number of open blocks past the bound,
and the compiler never opens more than `512` blocks before it refuses the next
one, so the leaf help always names exactly one block. That is the smallest
number of blocks which brings the rejected level under the bound; it is not
the number that makes the whole input fit when the source nests deeper. With
`fn main()` followed by nested blocks, 513 blocks including the function body
report the 513th `{` and need one block removed, and so do 514 and 600 blocks:
the first refused block is the same one in each, and the report stops there
rather than counting the rest of the file. A reader who removes one block from
a 514-block program still leaves 513 and is told the same thing again, so the
number is a statement about the first refusal and its position, not a promise
that editing by it makes an arbitrarily deep file acceptable.

Programs past the bound are rejected the same way regardless of the shape that
nests them, which is part of M1's guarantee that an input either builds or is
rejected with a diagnostic.

## Ambiguities resolved

- `if` and `while` conditions are unparenthesised expressions; a parenthesised
  expression is accepted because parentheses can always group an expression.
- A block used as a statement is just a nested scope; braces after a condition
  belong to the `if`, `while`, or `loop` that introduced them.
- `else if` is sugar for an `else` block containing a single `if` statement;
  it may be chained arbitrarily.
- `let x = if ...` is not valid: `if` is a statement and there are no
  if-expressions in M1.
