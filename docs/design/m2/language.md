# M2 language profile

[Design 0004](../0004-m2-library-and-client.md) · Draft for review.
The examples describe the proposed M2 edition. The
[M1 grammar](../../spec/grammar.md) and [semantics](../../spec/semantics.md)
continue to apply to unqualified builds. Rule references in the ledger
below are local to [draft RFC 0007](../../rfcs/0007-language-consistency-pass.md).

## Compatibility ledger

| Item | M2 choice | M1 case and migration |
| --- | --- | --- |
| 001 | `if`, blocks and `match` produce values. All continuing paths agree. | `if vip { 0 } 10` silently drops 0 in M1. Write `if vip { 0 } else { 10 }` for a choice. |
| 002 | Only unit in statement context. `discard expr;` consumes an ordinary value explicitly. | Change a deliberately ignored value call `f();` to `discard f();`. Handle a result explicitly. |
| 003 | Require `;` on simple statements, including control transfers. | Change `return n }` to `return n; }`, likewise for `break` and `continue`. |
| 004 | At most one comparison per ungrouped comparison expression. | Use `(a < b) == flag` for grouping. For a range, bind an effectful middle operand once and preserve evaluation order. |
| 005 | Reject a duplicate in the same block or any shadow of a parameter. Allow a nested local to hide another local. | Use `let mut remaining = n;` at function entry for a countdown. No new warning stream. |
| 006 | One trailing comma in each nonempty `list` production. | `f(x,)` becomes valid. `f(,)` stays invalid. Type arguments have fixed arity and no trailing comma. |
| 007 | `Int` retains checked signed 64-bit arithmetic. Byte reads widen to Int. | No width aliases, mixed signed arithmetic or conversion family in this slice. |
| 008 | Built-in `Result<T, E>` for failure, `Option<T>` for absence. | Two unrelated optional fields remain legal data. They do not fulfill a result-returning signature. |
| 009 | Closed matches enumerate constructors. Allow a final wildcard only for `Int`. | A new case requires an explicit arm even when grouped handling would be shorter. |
| 010 | Plain read, `inout` mutation, `take` formal and `move` actual for transfer. Accepted for `--edition=m2` on 2027-01-02 (RFC 0007 REQ-010, RFC 0005 step 09 decision). | M1 scalar arguments still copy and treats `take`/`inout`/`move` as ordinary identifiers. See [ownership](ownership.md). |
| 011 | Grouping preserves validity and type. `print` accepts `Str` values. | `(print("x"));` and `print(("x"))` become valid. Unit never becomes a stored value. |
| 012 | One formatter with a byte-idempotence check. | Formatting is separate from edition migration. See [tools](tools-and-builds.md). |

`_` remains an ordinary identifier outside patterns. `let _ = x;` binds
a name, with the same duplicate checks as any local. It cannot store a
result. New reserved words in M2 are `record variant match discard take move inout`
(`pub import test` remain reserved by their respective RFCs as those steps land). Built-in type names `Str String Bytes
ByteBuffer Array Slice Vec Option Result Copy Utf8Error` and intrinsic names in the
[core table](ownership.md#core-operations) are reserved for their
respective namespaces. Rename conflicts before changing editions. No
keyword is added to the M1 lexer.

## Grammar delta

The following compact EBNF replaces the indicated M1 productions. `list(X)`
means `X { "," X } [ "," ]`. `id` follows M1 identifier rules. A type parameter name must not be `Int`, `Bool`, `_`, `Copy`, `Option` or
`Result`, nor the name of any `record` or `variant` declared in the same file
(`E0201` at the parameter name; ordinary value bindings such as a local `let T`
are in a separate namespace and stay legal). Type
arguments use angle brackets only in type or declaration context. In a
type, split a closing `>` from `>=` when the next token is assignment.
Expression calls infer generic arguments. There is no expression-level
angle-bracket lookahead.

```ebnf
file       = { "import" id ";" } { [ "pub" ] (record | variant | function) | test } ;
record     = "record" id "{" list(field) "}" ;
field      = [ "pub" ] id ":" type ;
variant    = "variant" id "{" list(case) "}" ;
case       = id [ "(" type ")" ] ;
function   = "fn" id [ "<" id ":" "Copy" ">" ]
             "(" [ list(param) ] ")" [ "->" type ] block ;
param      = [ "take" | "inout" ] id ":" type ;
test       = "test" id block ;
type       = "Int" | "Bool" | "Str" | "Bytes" | "String" | "ByteBuffer" | "Utf8Error"
           | path | "Array" "<" type "," INT ">" | "Slice" "<" type ">"
           | "Vec" "<" type ">" | "Option" "<" type ">"
           | "Result" "<" type "," type ">" ;
path       = id { "::" id } | ("Result" | "Option" | "Vec" | "Utf8Error") "::" id ;
block      = "{" { statement } [ expr ] "}" ;
statement  = let_stmt | assign_stmt | while_stmt | loop_stmt
           | return_stmt | break_stmt | continue_stmt | "discard" expr ";"
           | expr ";" | if_expr | match_expr | block ;
comparison = additive [ ("==" | "!=" | "<" | "<=" | ">" | ">=") additive ] ;
unary      = ( "-" | "!" | "move" ) unary | postfix ;
postfix    = primary { "." id | "[" expr "]" | "?" } ;
primary    = INT | STRING | "true" | "false" | path
           | path "(" [ list(arg) | list(named) ] ")"
           | "print" "(" [ list(expr) ] ")" | "(" expr ")"
           | "[" list(expr) "]" | if_expr | match_expr | block ;
arg        = [ "inout" ] expr ;
named      = id ":" expr ;
if_expr    = "if" expr block { "else" "if" expr block } [ "else" block ] ;
match_expr = "match" expr "{" list(arm) "}" ;
arm        = pattern "=>" block ;
pattern    = "true" | "false" | [ "-" ] INT | "_" | path [ "(" id ")" ] ;
```

The remaining binary levels retain M1 precedence and left-to-right
evaluation, including short circuiting. Add longest-match `::`, `=>`, `.`,
`[`, `]` and `?`. Within types a path denotes a declared type or type
parameter. In expressions a path can designate a variable, function,
constructor or intrinsic. Check each use by position. Patterns require
a case path, except for literals and the reserved wildcard position.
A named list starts with `id :`. A declaration and constructor share a
type name, so a record uses `Point(x: 2, y: 3)`. A field never uses braces
in expression position. This keeps `if ready { ... }` and `match item { ... }`
unambiguous. Calls accept only positional arguments. A named list on a
function and a positional list on a record fail at the first wrong slot.

Parse a block-like expression through its postfix and binary continuations
before deciding its role. Immediately before `}` it is a tail. With another
statement following, a bare block, `if` or `match` is a unit statement with
no terminator. A following `;` is allowed only on a simple expression
statement, including a grouped unit expression. A possible binary continuation
such as `-` binds to the preceding expression. Start an intended separate
computation with `let` or `discard`. `while` and `loop` stay statements.
Require the simple-statement terminator even immediately before `}`.
For example, `print(1)` immediately before `}` is a unit tail, whereas
`print(1);` is a statement. A bare block-like expression followed by a
semicolon fails at that semicolon. Parentheses permit the generic
expression-statement spelling only if the grouped value has unit type.

### Type and name rules

- Collect top-level declarations before checking bodies. Type identity
  consists of module and declared name. Reserve a single declaration name
  for each function, record or variant within a module. Fields and cases
  have per-type namespaces. Locals and callable declarations retain the M1
  distinction. Resolve qualified paths through direct imports only.
- Reject duplicate, missing, extra or out-of-order fields. Check each
  expression once, in written order, against its declared type. `r.x`
  resolves by the receiver's nominal type. Fields are read-only projections
  in this slice. Replace a mutable record as a whole. A private field
  prevents external construction. No structural conversion or record update
  syntax.
- A case carries zero or one value. Write `Color::Red` or `Reply::Count(3)`.
  The same qualified path appears in a pattern. Reject payload omission,
  surplus parentheses on an empty case and wrong payload type. A record
  payload can carry multiple fields. Destructure it with ordinary projections
  in the arm.
- `Option::None` and `Option::Some(v)` use an expected `Option<T>`,
  or infer `T` from `v` in `Some`. Require an annotation when an inner
  type is unknown. `Result::Ok` and `Result::Err` use the declared result
  of a return or tail, including branch tails. Neither a null sentinel
  nor truthiness exists.
- Reject cycles in types stored by value, including paths through arrays,
  options and variant payloads. Reject recursive container element types in
  this slice too. All stored layouts are finite before code generation.
  Plain `Int` and `Bool` retain their M1 operators. No automatic equality,
  ordering, printing, numeric conversion or serialization for aggregates.
- Inference flows from a signature, an annotation or the initializer.
  A later assignment cannot decide the type of an earlier local. Generic
  bodies are checked using only the declared bound. See
  [the specialization limits](compiler.md#generic-functions).

### Branches and patterns

A continuing arm of a value expression produces exactly the expected type,
or the first continuing arm fixes it when there is no expectation.
`return`, `break` and `continue` contribute no value at the join. If all
paths exit, control does not continue and no value slot is needed. Still
check unreachable source for static errors. A missing `else` supplies a
unit path. It fails in a value-requiring position. Unit is allowed as the
tail of a unit function or a statement block and cannot be bound, passed
as data or explicitly returned as an expression.

```text
fn fee(vip: Bool) -> Int {
    if vip { 0 } else { 10 }
}

fn count_or_zero(v: Option<Int>) -> Int {
    match v {
        Option::Some(n) => { n },
        Option::None => { 0 },
    }
}
```

1. Evaluate the subject once into a temporary. Validate patterns in written
   order against its type. A payload introduces a fresh immutable arm local.
   No guards, alternative patterns, bare catch-all bindings or nested
   refutable patterns. Nest another match to inspect the payload. The
   name `_` cannot stand for a payload binding in this profile.
2. For a variant, track a bit per declared case. For `Bool` use two bits.
   Reject duplicates at the later pattern. Reject a wildcard here. At the
   `match` keyword list all missing cases in declaration order. Check arm
   bodies in written order only after coverage succeeds.
3. For `Int` use a set of mathematical literal values, then require one
   final `_`. Equal spellings such as `00` and `0` collide. Apply M1
   literal bounds before negation. The minimum integer is covered by the
   wildcard. Diagnose a following arm at its pattern.
4. At runtime only the selected arm executes. An exited arm has no join
   edge. Ownership of a moved subject passes to its selected payload or
   ends with the matched value. See [the resource rules](ownership.md).

### Discriminating edits

| Rejected M2 input | Nearby accepted form | What to check |
| --- | --- | --- |
| `let p = Point(y: 1, x: 2);` for `x,y` | `Point(x: 2, y: 1)` | Point at `y`. Never auto-reorder calls. |
| `let n = if b { 3 };` | `let n = if b { 3 } else { 0 };` | Missing value path, no invented default |
| `if b { 3 } print(1);` | `if b { discard 3; } print(1);` | Explicit discard is a user decision |
| `a < next() < c` | `let left = a; let mid = next(); let ok = left < mid && mid < c;` | Only propose range intent for review. Do not duplicate `next()`. |
| `let x = Option::None;` | `let x: Option<Int> = Option::None;` | Unresolved element type |
| `discard parse_quantity(s);` | Match both cases or propagate from a compatible function | No bypass through grouping |
| `if b { return 1 }` | `if b { return 1; }` | M2-specific insertion before the brace |

Before a decision, run the M1 fixtures, repair controls and grammar examples
under both profiles in CI. Inventory newly accepted and newly rejected
inputs with rule and span, compare production and diagnostic counts, and
review common mistakes for each changed rule. Those measurements have
not been made for this proposal.
