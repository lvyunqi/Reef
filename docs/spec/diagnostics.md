# Diagnostics

Normative requirements in this document use identifiers `REQ-070` to
`REQ-079`, and `REQ-090`.

## What is reported

**REQ-070.** Compilation stops at the first error. A failed build MUST report
exactly one diagnostic on standard error and exit with status 1 when the
failure is an error in the source file (lexing, parsing, or checking); a
driver error (REQ-077) is reported instead in the other cases and also exits
with status 1. No failed build may create or modify the output file.

**REQ-071.** A diagnostic is located at a source position. In text form the
location is `<file>:<line>:<column>`; `<file>` is the path string given to
`reef build` (escaped as REQ-090 describes), and `<line>` and `<column>` are
one-based as defined in [lexical.md](lexical.md) `REQ-002`. The position is
the start of the token or construct identified in the registry below.

**REQ-072.** Every diagnostic carries a stable code (`E` followed by four
digits), a short message saying what is wrong, a one-sentence reason saying
why, and one sentence suggesting a fix that is valid in the context where the
error is reported: following the help must not lead to another error that
the language rules force. The registry below fixes the codes, their meanings,
and where they are reported. Wording of messages and sentences may change
without notice; the code and the location are the stable interface that tests
and tools may rely on.

The help is chosen from the position of the expression, not only from the
expression's own shape:

- a unit value or `print` in a value position names the type that position
  needs, and a parenthesised call or `print` is told to drop the parentheses
  before it becomes a statement, because an expression statement must be an
  unwrapped call; the same applies to a nested operand, which names the
  operand type and the outer step;
- a call, a name, or an operator whose result cannot satisfy a non-unit
  function tail or a `return` operand names the value the function needs
  instead of an edit that would fail there again;
- a unit operand of `==` or `!=` is replaced by a value of a comparable
  type, because `()` is never a comparable operand;
- a name inside an operator operand whose operator result cannot satisfy
  the surrounding condition, `return`, function tail, or expected type
  names both steps: the declaration that satisfies the operator and the
  edit that satisfies the position (for example comparing the result to get
  a `Bool` condition); the outer requirement is kept through nested
  operators, so `if missing * 2 + 1 {}` and `if -missing + 1 {}` keep it
  two levels deep, and the step names the operator that produced the
  value (for example `the `!` expression`);
- an `E1103` whose call, after its argument count is fixed, would still
  not satisfy the position (a unit callee where a value is required, or a
  callee returning another type) names that second step too: compare the
  result for a condition, call it as a statement before supplying the value,
  or supply an expression of the needed type;
- a `print` used as an `if` or `while` condition is told to move the call to a
  statement first and give the condition a `Bool` expression, rather than only to move
  it, which would leave an empty condition;
- a name used as a comparison operand before the other side's type is known
  names both comparable types, never "the other side's type" when that side
  could be unit, and an `E1002` unknown callee names the return type or
  statement step its position needs; when the sibling's type is clear from
  its syntax the help names that type alone, as for `true == missing` or
  `missing == 1`;
- the operator type rules live once on `hir::HType`: a binary operator's
  result and operand type, a unary operator's result, and the type a declared
  return type denotes are read through one implementation by both the parser's
  syntactic view and the type checker, so the two cannot disagree. A binary
  `operand` result of `Unit` marks an equality operator, which accepts two
  operands of either comparison type and leaves the choice to the sibling;
- a repair that the checker reports is verified by a library-level table in
  `compiler/tests/diagnostics.rs`: each row pairs a rejected program with its
  exact code, line, column, message, reason and help, the edits applied to
  the rejected source to produce the repaired program, and a legal nearby
  control; the test applies the edits, checks the rendered text and JSON
  forms carry exactly those fields, and re-runs the whole library pipeline
  on the repaired source and the control;
- the edits of an enclosing position are carried into a nested error for
  the tested positions: an argument, unary operand or binary child inside
  a call or operator that is itself an operand of `==` or `!=` names the
  unit sibling's statement and replacement (or the conflicting sibling's
  type change) as well, and the case where the failing operand is on the
  left uses the right side's syntax type as its peer. A unit call whose own
  argument failed also carries the destination it no longer satisfies: a
  unit tail or a discarded statement adds nothing, while an initializer,
  `print` argument, `return` operand and comparison each name their value,
  and a unit return operand adds the bare `return;`. The sibling of a
  repaired comparison operand takes the type the inner operator produces,
  so an arithmetic child asks for an `Int` sibling and a comparison child
  asks for a `Bool` one. When a non-equality operator's operand fails and
  the sibling operand has another non-unit type, the help also names
  replacing the other operand (`1 + g() + true` and `print(1 + g() < true)`
  name both edits). A replaced enclosing call frame names its own edit once
  and drops the steps inside it, while the frames outside it still check
  their positions against the replacement value (`n(b(b(1` keeps the outer
  compare step). Other nested forms and a second alternative that
  changes only one operand of a mixed-type operator are not guaranteed to
  name every remaining edit;
- later help steps compose from the facts a diagnostic carries, not from the
  wording of its help sentence: using a unit-returning function's name as a
  value records that fact for a call argument's value step, and a help that
  already names replacing the other operand (or both operands) records that
  fact so the wrong-sibling step is skipped. The facts are internal and do
  not change the rendered text or JSON output;
- an annotated `let` initializer's mismatch help starts at the block that
  declares the binding and follows its real uses: the next initializer that
  shadows the name still reads the old binding, a condition, function
  argument, return operand, function tail or equality peer fixes the type,
  an assignment records the type its value forces, and a binding whose uses
  conflict names the additional edits (for example changing the assigned
  value as well) instead of a single annotation change that fails again;
- a call whose own result is discarded still consumes its arguments, so a
  recursive call used as a statement argument keeps the return type, and a
  bare `return;` in a function that also has value returns names the tail
  value the completing path still needs; a recursive call whose result
  feeds an operator inside a discarded nested-block tail (`{ f(n - 1) + 1 }`)
  keeps the return type while a bare call in a discarded tail (`{ f() }`)
  does not;
- the replacement for an operator inside another operator produces the
  immediate enclosing operator's required operand type, not that
  operator's result type (`(true + 1) < 2` names an `Int` expression for the
  addition and the print step for the comparison);
- moving a call to a statement fills the hole it leaves: a `let`
  initializer names the value that keeps the binding (typed or inferred),
  a unit tail names the complete value to print, a condition names a
  self-contained comparison such as `0 < 1`, and a parenthesised call
  drops its parentheses first. Under `--edition=m2` a value-returning call
  may not become a discarded statement at all (REQ-002), so the `E1103`
  help for such a call names printing or binding its result instead of
  moving it to a statement, and an end-of-file completion that closes a
  value-returning call in a statement or unit-tail position names printing
  its result too and withholds the mechanical append; the M1 edition keeps
  its wording and append;
- a help that changes a function's signature accounts for the rest of the
  body in the tested cases: removing a return type is offered only when no
  reachable tail, value return or recursive call conflicts, changing a
  tail's expected type names every `return` statement, and declaring
  `main` without parameters names a local `let` binding for each removed
  parameter the body still reads or writes while it is visible (mutable
  only when the body assigns to that parameter outside a `let` that
  shadows it; the shadowing initializer still reads the parameter, and a
  shadow inside a nested block ends with that block), or the value to
  print or remove when the removed return
  type had one. Calls to `main` in other functions are part of the same
  edit: a pass-argument call and a consumed result are named too, including
  a `main()` operand of `==`/`!=` whose sibling has no syntactic type; a
  parameter, a visible local binding or a value-returning call on the
  sibling side fixes the named sample (`x: Bool` names `false`, a call
  returning `Bool` names `false`); a `let` initializer is read before its
  own binding is introduced and a shadowing binding hides the outer name,
  and a binding initialized by `main()` takes the type its uses in the
  block require (`let x = main(); x == true` names `false`), with the
  binding-use walk reading its operator operands and sibling types from
  the same shared `HType` rules and syntactic view; a
  `main()` tail call is named only when the enclosing function declares a
  return type, because after the repair a unit function's `main()` tail is
  a legal unit call. A used `main()` result names the sample its position
  requires: a comparison or arithmetic operand, an `if` condition, a `let`
  annotation or a call argument picks `Int` or `Bool` accordingly (a group
  needing both names `false` for the `Bool` uses and `0` for the `Int`
  uses instead of one sample), an
  unconstrained use falls back to the former return type, and a discarded
  statement or a call as the repaired unit tail adds no replacement;
- an `E0201` at the end of the file asks for the missing text (there is
  no token to remove) and, when the file still has open blocks, function
  parameter lists, or parentheses, names every closing token still owed —
  including repeated ones such as two `)` in `print((1`, counting the innermost
  closer that the message itself already requests, a `;` whose `let` or
  assignment initializer was parsed, and the `}` of a block the completion
  itself opens — so a fix for the reported token does not leave the file
  rejected for a missing closer. Completion is centralized over that
  outstanding stack, the `main` signature and the enclosing return type: in
  a function that declares a return type, a statement cut off at end of
  file (`let`, assignment, call or `print` argument list, or a condition
  whose block is still owed) names every inner closer, then a tail value of
  the declared type, then the function body's own `}`, while a `return`
  expression at the function's own level and a block-level tail expression
  keep the plain closer and add no tail value; a `return` inside a branch
  or loop still owes the function tail, because that path alone does not
  end the function. A statement candidate that becomes a binary tail
  (`one() + (2`) is a tail value, not a statement. An unfinished
  parenthesised expression that is the block's value names the `print`
  statement or typed replacement it needs (`(1` in `main`, `(true` in an
  `Int` function, `{ "s"` in a nested block), and one inside a nested block
  of a value-returning function closes the inner block before the tail. A
  missing value-returning body names `{ 0 }` or `{ true }`; a nested block
  counts every inner brace before the tail value; and a grouped `print` or
  call is classified through its parentheses, with a statement form saying
  to remove them first (`(print(1));` is not a statement). An end-of-file
  prefix that cannot be completed into a legal program by appending text
  names the removal on the covered paths: a `main` parameter list that has
  already started (`fn main(x` or `fn main(x: Int,`) asks to remove the list
  and write `fn main() { }`, because completing it would fail `E1006`; a
  `main` that closed its list with parameters or declared a return type
  (`fn main(x: Int)`, `fn main() -> Int`, or inside its body) asks to remove
  them, including a `main` with parameters that ends after `->`; the named
  completion is checked as an edit to the prefix in the parser tests only
  where the test applies it, and a path outside the listed prefixes is not
  covered; an unfinished `return` names the declared type or the removal (removing
  a value that opened a group drops its parentheses from the owed closers),
  a
  condition that is a unit call or `print` names moving it to a statement
  and the `Bool` comparison, and a `let` initializer that is a group or
  `print` names the binding value it still owes; a nested argument list cut
  off at end of file names the enclosing call's parameter type for a moved
  `print`, the enclosing remaining parameters, each closing `)` once (a
  closer the completion already names is not repeated in the owed list),
  and a condition's comparison or unit-call move; a nested call closes
  before the enclosing remaining parameters are named, and inside a condition
  the comparison follows the position the call fills: an `Int` result in a
  `Bool` operand or parameter slot is compared at that position (in
  parentheses for an operand so `!` and `==` keep the call as its operand), a
  top-level operator inside the condition or the outermost call decides
  whether the condition itself is compared (an `Int` result) or moved (a unit
  call or `print`), and an operator that already produces the condition's
  `Bool` adds no step; a value
  tail in a unit function or `main` (`fn main() { 1`) is told
  to print it or remove the value rather than close the block with a
  value; a `return` value at end of file names the unit `return;` or the
  mismatched replacement through the value's groups (`fn main() { return 1`,
  `fn f() -> Int { return (true)`), and a `return` inside a nested block
  counts each inner brace once before the tail value; an `Int` condition
  (`if 1`, `while (1`, an `else if 1` branch or a closed `if ((1))`) names a
  `Bool` comparison and the owed block, and a group inside a condition whose
  type is `Int` replaces the condition instead of closing the group; an
  annotated `let` with a mismatched literal through parentheses
  (`let x: Bool = (1)`) names the replacement; a `print` used in a condition
  names moving the statement and replacing the condition; and a bare
  `return` at end of file offers `;` without a value in a unit function but
  a value in a function that declares a return type, because a bare
  `return;` there would fail `E1107`. An unfinished parenthesised expression
  counts every open `(` in the completion and reads the enclosing operator
  rather than the inner literal, so `1 < (2` in a `Bool` function closes the
  group instead of rewriting `2`, and a grouped `print` in a value function
  names the statement plus the tail value. A group whose inner value does
  not fit the enclosing operator's operand or the call argument slot names
  that replacement before the closer (`1 + (true` needs an `Int`, `!(1` a
  `Bool`, a `Bool` parameter compared with `Int` and a call argument as its
  declared parameter type), and a matching value still closes unchanged.
  The type requirement comes from the innermost enclosing construct: an
  assignment's value takes the visible target binding's type (`x = (true`
  with `x: Int` names the `Int` replacement), an operator's operand applies
  before the call slot around it, and an `==` or
  `!=` operand takes its sibling's syntactic type when that is clear, so
  `1 == (2` closes unchanged and `true == (1` needs a `Bool` replacement.
  When the inner operand fits but the enclosing operator's result does not
  fit the position around it (a `Bool` comparison in an `Int` slot or
  under an `Int` `let` annotation, or an `Int` condition), the completion
  names replacing the whole expression, and a condition whose result is
  already `Bool` replaces a mismatched operand inside the group instead —
  including a nested operator whose own result conflicts with its operand
  position, such as the equality in `if 1 < (2 == (3`. The parser tracks each `let` binding's type in its
  block scope, so a shadowing `let` (whose initializer still reads the old
  binding) decides the completion, and an inner block restores the outer
  names. Early end-of-file completions
  open the constructs they name: `fn main` asks for `() { }`, `fn` asks for
  a name plus `() { }`, `fn print` also names the rename, `fn f(x` for
  `: Int) { }`, `fn f(x: Int,` for the whole next parameter `y: Int` plus
  `) { }`, `fn f() ->` names `Int { 0 }` or `Bool { true }`, `print` for
  `()` and the owed closers, and `let` / `let x:` for a name/type, `=`,
  initializer and `;`. A call argument list at end of file distinguishes a
  pending element after a trailing comma (`print(1,` or `pair(1,`) from a
  finished argument list (`print(1`), names `print` rather than a generic
  callee, and for a declared callee reads its arity and parameter types:
  `pair(1` names the missing `, 0`, `g(1` on a zero-parameter callee names
  removing the extra argument, and a `print` nested as an argument of
  another call names moving the statement and passing a value. A trailing
  comma on a unit call inside a condition names the move and the condition
  replacement once (`if 1 + u(1,`), and a nested unit call in a value
  position names the move before the enclosing call and the value the
  position owes (`let z: Bool = u(u(1,`); an over-full unit call in a
  value position still names the move and the value (`let z: Bool = u(1,
  true`), and a `print` inside an operator whose result conflicts with the
  position names the outer position's type (`let z: Bool = 1 + print(1`).
  An
  end-of-file position that M1 restricts further names the restriction:
  `fn main(` asks for `) {}`, and a parameter list that already reached the
  limit of 1024 names removing the trailing comma or the extra parameter
  past the limit instead of completing one that `E0205` rejects; a trailing
  comma after an operand whose comparison result mismatches the parameter
  names the argument replacement once (`pair(1 != true,` does not repeat
  it), and a whole-argument replacement names the declared parameter type
  rather than an operator operand type (`pair(true != 1,` names `Int`); an enclosing call frame past its declared arity names removing the
  extra argument (`let z = n2(1, 2, n(1`), and an enclosing unit call that
  feeds another call's argument list names its move to a statement and the
  value the slot needs (`take(u(n(1`, `let z: Bool = u(u(u(1`); a `print`
  cut off before its `(` uses the same context: a standalone statement asks
  for `()`, while a value position or a nested call names the move to a
  statement and the value the position needs (`let x: Bool = print` names
  the `let` move and a `Bool` initializer, and `take(print` names the
  enclosing-call move and slot value) instead of writing `()` that would
  still fail the check.

**REQ-073.** In text format, which is the default, a diagnostic MUST be
written to standard error as exactly these three lines, each ending with a
line feed:

```text
<file>:<line>:<column>: error[<code>]: <message>
  = reason: <reason>
  = help: <help>
```

`<message>` has no trailing period. `<reason>` and `<help>` are complete
sentences ending with a period. Nothing else is written to standard error.

**REQ-074.** With `--error-format=json`, a diagnostic MUST be written to
standard error as one compact JSON object followed by one line feed:

```json
{"diagnostics":[{"severity":"error","code":"E1101","file":"hello.rf","line":3,"column":13,"message":"type mismatch: expected `Int`, found `Bool`","reason":"...","help":"..."}]}
```

The keys appear in exactly this order: `severity`, `code`, `file`, `line`,
`column`, `message`, `reason`, `help`. `severity` is the string `"error"`.
`line` and `column` are JSON numbers. Strings follow JSON string escaping
with non-ASCII characters written as UTF-8 bytes, not `\u` escapes, and `/`
not escaped. There is no whitespace between tokens. The `diagnostics` array
contains one object in M1.

**REQ-075.** For the same failed input, text and JSON formats MUST carry the
same code, file, line, column, message, reason, and help text.

**REQ-076.** A successful build writes nothing to standard output or standard
error. `reef --help`, `reef --version`, and `reef build --help` write to
standard output and exit 0 when the text is written; if standard output
rejects the write, the failure is a driver error on standard error with
status 1 ([cli.md](cli.md) `REQ-080`, `REQ-086`).

## Driver errors

**REQ-077.** Errors that are not about the content of a Reef source file are
not diagnostics: a missing or unreadable input file, an output path that cannot
be written, a link failure, an unsupported host, or an internal error. They
are written to standard error as a single line `error: <message>` followed by
a line feed, regardless of `--error-format`, and the build exits with status
1. Usage errors (unknown option, missing input file, unknown value for
`--error-format`) are also written as `error: <message>` followed by a usage
line, and the process exits with status 2 ([cli.md](cli.md) `REQ-085`).

The order in which these categories are decided is fixed:

1. Usage errors (REQ-085) are decided first, before any file is touched.
2. An output path that names the same file as the input is refused before
   the source is read.
3. Reading the input file, then lexing, parsing, and checking it. A source
   error here is a diagnostic (REQ-070). An unreadable input file is a driver
   error; a file that can be opened but whose bytes are not valid UTF-8 counts
   as unreadable (REQ-001).
4. On a host without the supported backend, the unsupported-host driver
   error (REQ-083) is reported after a successful check and before code
   generation; a source error found in step 3 is therefore reported on every
   host.
5. Code generation, then linking, then replacing the output. A failure in
   this step is a driver error and leaves the previous output untouched.

**REQ-078.** A diagnostic MUST NOT contain internal compiler details,
backtraces, or panic output. An unexpected internal failure is reported as a
driver error mentioning that an internal error occurred.

**REQ-079.** The codes in the registry are reserved for the meanings given.
Unused codes are not reassigned. New codes are added when new errors are
introduced.

## Registry

Codes in use in the M1 specification; `E0206`, `E1009` to `E1021`,
`E1108`, `E1112` to `E1140` are reachable only by the M2 edition (`E1108`
remains unreachable in M1 because no M1 expression has a non-unit type other
than `Int` or `Bool`):

| Code | Meaning | Reported at |
| --- | --- | --- |
| `E0101` | Unexpected character outside a string or comment | The character |
| `E0102` | Unterminated string literal | The opening `"` |
| `E0103` | Invalid escape sequence in a string literal | The backslash |
| `E0104` | Integer literal above `9223372036854775807` | First digit |
| `E0105` | Invalid integer literal (letter or identifier character directly after digits) | First digit |
| `E0201` | Unexpected token or end of file, where a specific token or construct was expected | The unexpected token, or the end of the file |
| `E0202` | An expression that is not an unwrapped call (including a parenthesised call) is used as a statement | First token of the expression |
| `E0203` | A `fn` definition appears inside a block | The `fn` keyword |
| `E0204` | An expression, block, prefix operator, or binary fold nests past the implementation limit | The first token that would open the level past the limit |
| `E0205` | A function declaration has more parameters than the implementation limit | The name of the first parameter past the limit |
| `E0206` | A comparison operator is the direct operand of another comparison operator without parentheses (M2 edition only; see [`REQ-004`](../rfcs/0007-language-consistency-pass.md)) | The second comparison operator |
| `E1001` | Use of a variable name with no visible binding (a declared function name is `E1008`, not `E1001`) | The name |
| `E1002` | Call of a name that is neither a declared function nor a visible variable | The callee name |
| `E1003` | Duplicate function name, or a function declared with the reserved builtin name `print` | The second function name, or the `print` name |
| `E1004` | Duplicate parameter name in one function | The second parameter name |
| `E1005` | The program has no `main` function | Line 1, column 1 |
| `E1006` | `main` declares parameters or a return type | The `main` name |
| `E1007` | A variable is called as if it were a function | The callee name |
| `E1008` | A function name is used as a value or assignment target | The name |
| `E1009` | A `let` declares a name already bound in the same block or shadows a function parameter (M2 edition only; see [`REQ-005`](../rfcs/0007-language-consistency-pass.md)) | The `let` name |
| `E1010` | A record or variant declaration reuses a name already declared by another record, variant or function (M2 edition only; see [`REQ-001`](../rfcs/0006-m2-records-variants-matching.md)) | The later declaration's name |
| `E1011` | A written type name is neither `Int` nor `Bool` nor a declared record, variant or `Option<...>` element type, or is a function name (M2 edition only) | The written type name |
| `E1012` | A record declaration names the same field twice (M2 edition only) | The second field name |
| `E1013` | A record layout contains itself directly or through other records (M2 edition only) | The field type that closes the cycle |
| `E1014` | An aggregate declaration or layout exceeds an implementation limit: more than 1024 record fields (`MAX_RECORD_FIELDS`) or 1024 variant cases (`MAX_VARIANT_CASES`), or an inline value size over 65536 bytes (`MAX_INLINE_BYTES`) (M2 edition only) | The first field or case past its limit, or the type name (or `Option` token) when the size limit is exceeded |
| `E1015` | A variant declaration names the same case twice (M2 edition only) | The second case name |
| `E1016` | A record or variant declaration uses the reserved built-in type name `Option` or `Result` (M2 edition only) | The declared name |
| `E1017` | A case constructor's payload shape is wrong: a payload-free case is written with parentheses, or a case carrying a payload is written without a payload value (M2 edition only) | The opening `(` (or the case start when parentheses are omitted) |
| `E1018` | A variant type name is used as a value or assignment target (M2 edition only) | The variant name |
| `E1019` | A case path `Type::Case` names a case the variant does not declare, or `Type` is not a closed variant (M2 edition only) | The case name after `::` |
| `E1020` | An aggregate layout contains itself through a variant payload or `Option<T>` element type (pure record cycles remain `E1013`) (M2 edition only) | The written type token that closes the cycle |
| `E1021` | The element type `T` of an `Option` constructor (`Option::None` or a payload-less `Option::Some`) cannot be inferred from an expected `Option<T>` type (M2 edition only) | The case constructor |
| `E1101` | Type mismatch where a value of a specific type is expected | The offending expression |
| `E1102` | `if` or `while` condition is not `Bool` | First token of the condition expression |
| `E1103` | Call passes a different number of arguments than the declaration has parameters | The callee name |
| `E1104` | Operator is applied to operands of the wrong type | The operator token |
| `E1105` | An expression that produces no value (unit) is used where a value is required (including the expression of an M2 `discard` statement and a value block that produces no value) | The expression (for a value `if` or value block, its opening brace when it has no tail, or the unit tail expression when it has one; for a `discard` statement whose expression is unit or grouped) |
| `E1106` | Assignment to an immutable binding or to a parameter | The assignment target name. An assignment to a plain `let` binding names `let mut`. An assignment to a parameter names a mutable local at the start of the function body, because a parameter list cannot declare `mut` and a per-iteration binding inside a loop would reset each pass: under M1 the local may shadow the parameter (`let mut a = a;`); under the M2 edition a `let` may not shadow a parameter (`E1009`), so the help names an independent mutable local with a fresh name (`let mut a_mut = a;`) and says to assign to that local instead. |
| `E1107` | A value is missing: bare `return;` in a non-unit function, or a non-unit body with no tail that can complete normally | The `return` keyword, or the function name |
| `E1108` | An argument of `print` is neither a string literal, an `Int`, nor a `Bool` | The argument expression |
| `E1109` | A string literal appears anywhere other than directly as a `print` argument | The string literal |
| `E1110` | `break` or `continue` outside any loop | The keyword |
| `E1111` | `print` is used where a value is required (including the expression of an M2 `discard` statement) | The `print` keyword |
| `E1112` | A non-unit value is discarded implicitly by an expression statement or a discarded block tail (M2 edition only; see [`REQ-002`](../rfcs/0007-language-consistency-pass.md)); its help also names the explicit `discard expr;` statement | The first token of the discarded expression, or its outermost parenthesis |
| `E1113` | An `if` used as a value is missing an `else` branch (M2 edition only; see [`REQ-001`](../rfcs/0007-language-consistency-pass.md)) | The `if` keyword |
| `E1114` | A branch of an `if` used as a value produces a different type from the other value-producing branches (M2 edition only; see [`REQ-001`](../rfcs/0007-language-consistency-pass.md)) | The branch's tail expression, or the branch's opening `{` when it has no tail |
| `E1115` | A record constructor omits one or more declared fields (M2 edition only; see [`REQ-001`](../rfcs/0006-m2-records-variants-matching.md)) | The closing `)` of the constructor |
| `E1116` | A record constructor writes a declared field out of declaration order (M2 edition only) | The field name that breaks declaration order |
| `E1117` | A record constructor or field projection names a field the record does not declare (M2 edition only) | The field name in the constructor or after `.` |
| `E1118` | A record constructor gives the same field more than once (M2 edition only) | The repeated field name |
| `E1119` | A field projection `base.field` is applied to a value that is not a record (M2 edition only) | The field name after `.` |
| `E1120` | A record constructor is given positional arguments, or a function call is given named field initializers (M2 edition only) | The first positional argument, or the field name of the first named initializer |
| `E1121` | A record type name is used as a value or assignment target (M2 edition only) | The record name |
| `E1122` | A match pattern does not match the type of the scrutinee (or names a case of another variant) (M2 edition only; see [`REQ-004`](../rfcs/0006-m2-records-variants-matching.md)) | The pattern's first token |
| `E1123` | Two arms of a `match` cover the same case or the same mathematical integer value (such as `0` and `00`), or both cover `true` or both cover `false` (M2 edition only) | The later pattern |
| `E1124` | A `match` on a closed variant misses one or more cases, a match on `Bool` misses `true` or `false`, or a match on `Int` is missing its final `_` arm (M2 edition only) | The `match` keyword |
| `E1125` | A wildcard `_` arm is used in a `match` on a closed variant or `Bool` (M2 edition only) | The `_` token |
| `E1126` | An arm of a `match` on `Int` appears after a `_` wildcard arm that already covers every remaining value (M2 edition only) | The later pattern's first token |
| `E1127` | A case pattern's payload binding shape is wrong: a payload case omits its binding, a payload-free case writes `()` or a binding, or `_` is used as a payload binding name (M2 edition only) | The `)` closing the pattern parentheses, or the offending binding token |
| `E1128` | The scrutinee of a `match` has type `()` (unit), or the qualifier before `::` in a case path is not a closed variant type name (M2 edition only) | The scrutinee expression (or qualifier) |
| `E1129` | An arm of a `match` used as a value produces a different type from the other value-producing arms (M2 edition only; see [`REQ-009`](../rfcs/0007-language-consistency-pass.md)) | The arm body's tail expression, or its opening `{` when it has no tail |
| `E1130` | A `Result<T, E>` value is stored in a `let` binding, parameter, record field, variant payload or `Option` element (M2 edition only; RFC 0006 step 08 decision) | The `Result` type name or the stored expression's first token (outermost parenthesis when wrapped) |
| `E1131` | A `Result<T, E>` value is discarded implicitly, with `discard`, into `print`, or in a `return`/tail position of a function that does not return the identical `Result` type (M2 edition only; RFC 0006 step 08 decision) | The outermost expression's first token (outermost parenthesis when wrapped) |
| `E1132` | Postfix `?` is applied to an expression whose type is not `Result<T, E>` (including `Option<T>`) (M2 edition only; RFC 0006 step 08 decision) | The `?` token |
| `E1133` | Postfix `?` is used in `main` or in a function whose return type is not `Result` (M2 edition only; RFC 0006 step 08 decision) | The `?` token |
| `E1134` | Postfix `?` propagates an operand whose `Result` error type differs from the enclosing function's `Result` error type; the message names both error types (M2 edition only; RFC 0006 step 08 decision) | The `?` token |
| `E1135` | A `Result::Ok` or `Result::Err` constructor has no expected `Result<T, E>` return or tail type from which to infer its type arguments (M2 edition only; RFC 0006 step 08 decision) | The constructor's first token |
| `E1136` | A `Result<T, E>` type argument is invalid: `T` is unit, a `Result` or not storable, or `E` is not a user-declared closed variant (M2 edition only; RFC 0006 step 08 decision) | The offending type argument token |
| `E1137` | A `Copy` bound is violated: a type argument is not `Copy` (for example `Result` or `()`), or a generic body applies an operator, `?`, `print`, `if`/`while` condition, `match` scrutinee or concrete non-`T` position to a `T` value (M2 edition only; RFC 0006 step 10 decision) | The `?`, `print` keyword or operator token (the generic call argument for a non-`Copy` substitution) |
| `E1138` | A generic call cannot uniquely infer its type parameter from argument positions (M2 edition only; RFC 0006 step 10 decision) | The generic call or the argument whose type cannot supply a unique substitution |
| `E1139` | A generic call's arguments disagree on the concrete substitution or `Option` shape of a type parameter (M2 edition only; RFC 0006 step 10 decision) | The conflicting argument expression |
| `E1140` | Generic monomorphization exceeds `MAX_GENERIC_INSTANCES` (1024) distinct instances in one program (M2 edition only; RFC 0006 step 10 decision) | The generic call that requests the 1025th distinct instance |
| `E1141` | A `Str` view is stored in a `let` binding, record field, variant payload, `Option`/`Result` element or function return slot (M2 edition only; RFC 0005 step 09a decision) | The `Str` type token for annotations/types, the binding name for an unannotated `let` initializer producing `Str`, or the `Str`-producing expression in a return position |

Codes `E0106` to `E0199`, `E0207` to `E0999` and `E1022` to `E1099` are
unassigned in M1 and reserved for future errors; `E1142` to `E9999` are also
unassigned.
`E0206`, `E1009` to `E1021` and `E1112` to `E1141` are used only under
`--edition=m2`, and `E1108` becomes reachable there for record and variant values.
Under that edition the `E1106` help for an assignment to a
parameter also differs, naming an independent mutable local with a fresh
name instead of a shadowing `let`. The
M1 edition keeps accepting `a == b == c` as two left-associated
comparisons and rejecting `a < b < c` with `E1104`, keeps accepting a
`let` that hides a binding in the same block or a parameter, keeps
discarding a non-unit value in an expression statement or a discarded block
tail, and keeps `if` a statement that cannot be used where a value is
expected. Under `--edition=m2` an expression statement or a discarded block
tail accepts only a unit value, and any other value is `E1112`: the
unreachable tail of a function body that cannot complete normally is also
a discarded position under M2, while a `return` statement, a value tail of
a function body that can complete normally, and the operands of an operator
are not discarded positions and keep their ordinary type rules. Because a
value-returning call can no longer stand as a discarded statement under M2,
diagnostics and end-of-file completions that would otherwise move it to a
statement name printing or binding its result instead (`E1103` at a
statement, unit tail or unit `return` operand, and the completions of a
value call cut off at end of file).

Under `--edition=m2` the explicit discard statement `discard expr;` also
exists ([`REQ-002`](../rfcs/0007-language-consistency-pass.md)): it is a
simple statement, so it ends with `;` even directly before `}` (REQ-003),
and `discard` is a reserved word there, so it cannot name a function, a
parameter, a `let` binding or an assignment target (a name, or an
expression or `print` argument, spelled `discard` is `E0201` at the word).
The expression after `discard` is checked as a value position: its own
errors come first, a non-unit value is consumed and discarded, a `print`
expression is `E1111` (with a help that removes `discard` and, when
grouped, the parentheses), and an expression of type `()` is `E1105`
because there is no value to consume (with a help that removes `discard`,
and the parentheses of a grouped call). A `discard` with no expression
(`discard;` or `discard }`) is `E0201` at the next token, and a value `if`
inside `discard` is checked as a value `if`, so a missing `else` is `E1113`
there. The M1 edition keeps `discard` an ordinary identifier and has no
discard statement.

Under `--edition=m2` a block is also an expression
([`REQ-001`](../rfcs/0007-language-consistency-pass.md)): `{ ... tail }`
may appear wherever a value is expected, and its tail is the block's value.
In a discarded or unit-expected position the block keeps the discarded
rules (a non-unit tail is `E1112`). In a value position a block without a
tail or with a unit tail is `E1105` at the block's opening `{` (or at the
unit tail), and a tail of another type is `E1101` at that tail. A block
that cannot complete normally takes no part in a value position and takes
the type the position requires. An expression that contains an always-exiting
value `if` or block as an operand or argument (other than a short-circuited
right operand of `&&` or `||`) never completes normally, so a value
function body ending in it owes no tail value. A bare block expression
before other code is a statement with no terminator, and a semicolon
directly after it is `E0201` at that semicolon. The M1 edition keeps a
block a statement only and rejects it where a value is expected.

Under `--edition=m2` an `if` is also an expression ([`REQ-001`](../rfcs/0007-language-consistency-pass.md)):
it may appear wherever a value is expected (a `let` initializer, an
assignment value, a `return` operand, an argument, an operand, a condition,
a branch tail or a block tail). Used as a value it needs an `else` branch;
a missing `else` is `E1113` at the `if` keyword, and its help names the
required branch type when the surrounding position or a checked branch
fixes it. Every branch that can complete normally must produce the same
type; a branch whose tail has another type is `E1114` at that tail
expression, and a branch that produces no value (`()`) is `E1105` at its
opening `{` when it has no tail or at the unit expression when it has one.
A `return`, `break` or `continue` branch always exits and takes no part in
the type; when every branch exits the `if` itself produces no value and
its consumers see no join. An `if` used where the value is discarded (an
expression statement, a discarded branch or tail, or a unit tail) stays a
statement: no `else` is needed, each branch is checked with the discarded
rules (so a non-unit branch tail is `E1112`), and a semicolon directly
after a bare `if` statement is `E0201` at that semicolon because a
block-like statement takes none.

Under `--edition=m2` parentheses affect grouping only, never validity
([`REQ-011`](../rfcs/0007-language-consistency-pass.md)): a parenthesised
`print` or call is an expression statement like the bare call
(`(print(1));`, `(g());`), a string literal wrapped directly in
parentheses is still a direct `print` argument (`print(("x"))`), and a
block-like `if` or block keeps its statement rule and semicolon rejection
(`E0201` at the semicolon) through outer parentheses. A non-call expression
statement (`(1 + 2);`, `("a");`) stays `E0202` in both editions, a
parenthesised value call is still discarded implicitly only if it does not
use `discard` (`E1112` at the outermost parenthesis), a grouped unit call
in a value position is still `E1105`, and a grouped string outside `print`
is still `E1109`. The M1 edition keeps rejecting `(print(1));` as `E0202`
and `print(("x"))` as `E1109`.

Under `--edition=m2` records exist
([`REQ-001`](../rfcs/0006-m2-records-variants-matching.md),
[`REQ-006`](../rfcs/0006-m2-records-variants-matching.md),
[`REQ-007`](../rfcs/0006-m2-records-variants-matching.md)): a top-level
`record Name { field: Type, ... }` declares a nominal product type, `record`
is a reserved word (using it as a name is `E0201`), and `.` is the field
projection token (under M1 both are unchanged: `record` is an ordinary
identifier and `.` is `E0101`). Record names share the declaration
namespace with function names. Declaration checks run after function name
duplicates (`E1003`) and before `main` existence (`E1005`): record and
function names must all be distinct (`E1010` at the later declaration's
name), field names unique within one record (`E1012` at the second field),
field types resolvable to `Int`, `Bool` or a declared record (`E1011` at
the field type, and at the type of any function parameter, function return
or `let` annotation before bodies are checked), and layouts acyclic
(`E1013` at the field type that closes the cycle, naming the path) and
within the limits (`E1014` at the first field past 1024 fields or at the
record name when its layout exceeds 65536 bytes). A type with a record name
whose layout is `size` bytes stores its fields inline in declaration order,
each field starting at its natural alignment (`Int` and `Bool` both align
to 8 bytes and occupy 8 bytes, and nested records align to 8 bytes), with
padding after fields when needed; the record's alignment is 8 and its size
is rounded up to a multiple of 8.

A record value is constructed with named fields in declaration order:
`Point(x: 1, y: 2)` is a construction when the list begins with `id :`,
whereas `Point(1, 2)` is a positional call. One trailing comma before `)`
is accepted (RFC 0007 `REQ-006`). Construction checks run at the first
offending field in written order, and field values are evaluated and
checked left to right as written (RFC 0006 `REQ-006`): an unknown field is
`E1117` at the field name, a repeated field is `E1118` at the repeated
name, a field written before the field declaration order expects is
`E1116` at that field's name, and each field value must have its declared
field type (`E1101` at the value). A constructor with fewer fields than
declared is `E1115` at its closing `)`, naming every missing field and a
sample value for each. A positional call to a record name is `E1120` at
its first argument (`Point()` is `E1115` when fields are missing), and a
named list passed to a function name is `E1120` at the first field name.
Two records with the same fields but different names are different types,
so passing one where the other is expected is `E1101` naming both record
names. A field projection `base.field` binds tighter than unary and binary
operators and chains left to right (`a.b.c` is `(a.b).c`): `base` is
checked first, a non-record base is `E1119` at the field name after `.`,
and an unknown field on a record is `E1117` at that field name.

A record value copies on `let`, on assignment to a `mut` binding and on
passing to or returning from a function (RFC 0006 `REQ-007` for
scalar-only records: fields are read-only and only whole records can be
reassigned with `let mut`). Records have no automatic equality, ordering,
arithmetic, logical or negation operators (`E1104` at the operator, whose
help says records have no such operators), cannot be a condition (`E1102`),
and cannot be printed (`E1108` at the argument of `print`, which says
`print` takes only string literals, `Int` and `Bool`). Discarding a
record implicitly is `E1112` with a help that does not suggest `print`
(`discard expr;` is the explicit form). A record type name used as a value
or assignment target is `E1121` at the name, with a help giving a sample
constructor of that record; other helps that suggest a value of a record
type also give a sample constructor such as `Point(x: 0, y: 0)`. The M1
edition keeps every one of these rejections unchanged: no `record`
declaration parses there, `.` is `E0101`, `record` remains an ordinary
identifier, and `E1108` remains unreachable there.


Under `--edition=m2` closed variants, `Option` and `match` exist
([`REQ-002`](../rfcs/0006-m2-records-variants-matching.md) to
[`REQ-005`](../rfcs/0006-m2-records-variants-matching.md), and RFC 0007
[`REQ-009`](../rfcs/0007-language-consistency-pass.md)): a top-level
`variant Name { Case, Case(Type), ... }` declares a nominal closed sum
(`variant` and `match` are reserved words under M2 and ordinary names in M1;
`::` and `=>` are tokens only when lexed under M2, otherwise `:`/`:` and `=`/`>`).
`Option<T>` is the built-in closed variant with cases `None` (tag 0) and `Some`
(tag 1); an optional type is written `Option<T>` in annotations and
signatures. Declaration and layout checks run with record checks before `main`
existence: variant names share the record and function namespace (`E1010` at
the later declaration's name), `Option` as a declared type name is `E1016` at
the name, case names are unique within a variant (`E1015` at the second case),
payload types resolve like field types (`E1011`), at most 1024 cases and 65536
bytes per inline value (`E1014`), and layouts are acyclic through record
fields, variant payloads and `Option` element types (`E1020` for cycles
involving a variant or `Option`, `E1013` for pure record cycles). Variant
layout is an 8-byte zero-based declaration-order tag followed by 8-byte-aligned
storage for the largest payload (`None` and `Some` tags 0 and 1).

A variant value is constructed with `Variant::Case` (payload-free) or
`Variant::Case(value)` (one payload value), and `Option::None` /
`Option::Some(value)` for `Option`. A payload-free case written with `()` and
a payload case missing its value are `E1017` at the `(` (or at the case
expression when the `()` is omitted); a wrong payload type is `E1101` at the
payload expression. `Option::Some(v)` infers `T` from `v` unless an expected
`Option<T>` fixes it, and `Option::None` requires an expected `Option<T>` (a
binding annotation, parameter, return or expected context) or is `E1021` at
the constructor. An unknown case is `E1019` at the case name after `::`, a
qualifier that is not a variant type name is `E1128` at the qualifier, and a
bare variant type name used as a value is `E1018`.

A `match` expression is `match scrutinee { pattern => { ... }, ... }` with a
nonempty arm list and one optional trailing comma (`match` is an expression
in value and discarded positions; a bare `match` statement followed by
another statement takes no `;`, and `;` after it is `E0201`). The scrutinee
must have type `Int`, `Bool` or a closed variant (`E1128` for `()`). Patterns
are checked in written order before arm bodies: a pattern is `true`, `false`,
an integer literal (optionally negated by `-`), `_`, or a case path
`Variant::Case` / `Variant::Case(binding)`. A pattern of the wrong type or
variant is `E1122` at its first token; a case pattern's binding shape must
match its case (`E1127` at the closing `)` or binding); two arms covering the
same case or integer value are `E1123` at the later pattern (leading zeros do
not distinguish `00` from `0`); a `_` pattern on a variant or `Bool` is
`E1125` at `_`; and an arm after `_` on `Int` is `E1126` at its pattern.
When no pattern error occurs, coverage is checked: a missing case on a
variant (listed in declaration order with a sample binding for payloads),
a missing `true` or `false` on `Bool`, or a missing `_` on `Int` is `E1124`
at the `match` keyword, listing every missing case. Only after coverage
succeeds are arm bodies checked in written order. Each case payload binding
introduces an immutable local of the payload type scoped to that arm. A
continuing arm in a value position produces the expected type (or the first
continuing arm's type): a branch of another type is `E1129` at its tail (or
opening `{`) and a unit tail is `E1105` at the tail or `{`. Arms that always
`return`, `break` or `continue` add no join value; if every arm exits, the
`match` does not continue. At runtime the scrutinee is evaluated once, only
the selected arm runs, and `match` binds no payload outside its arm. Aggregates
(variants, `Option` and records containing them) copy by value on `let`,
assignment, argument passing and return, reject operators with `E1104`,
reject `print` with `E1108`, and are `E1112` (without a `print` suggestion)
when discarded implicitly. The M1 edition keeps every one of these
rejections unchanged (`variant` and `match` ordinary identifiers, `::` and
`=>` unlexed, `E1122`–`E1129` unreachable).

Under `--edition=m2` (RFC 0006 step 08 decision, accepted 2026-12-30), built-in
`Result<T, E>` has cases `Result::Ok(v)` (tag 0) and `Result::Err(e)` (tag 1).
It is written in function return types (`T` storable and non-unit, `E` a
user-declared closed variant; arity or spelling errors at a return type use
`E0201` when written bare or with one argument in sema, and `E1136` when a
type argument violates `T`/`E` constraints). Constructors `Result::Ok` and
`Result::Err` infer both parameters from the declared `Result` return or tail
type of the enclosing function or branch (`E1135` otherwise). A `Result`
value is consumed only as a `match` scrutinee, the operand of `?`, or a
forwarded `return`/tail of the identical `Result` type (through parentheses,
value blocks and continuing `if`/`match` branch tails). Storage is `E1130`;
discarding (implicitly, `discard`, `print` or non-`Result` return/tail) is
`E1131` at the producer's outermost start token. Postfix `?` checks the
operand expression's own errors first, then its `Result` type (`E1132` at
`?`), then the enclosing non-`main` `Result` return type (`E1133` at `?`),
then error-domain identity (`E1134` at `?`, naming both error types). At
runtime `?` evaluates its operand once: `Ok(v)` yields `v`, while `Err(e)`
copies `e` into the enclosing function's `Result` return buffer with tag 1
and returns early without evaluating later statements. Under `--edition=m1`,
`?` remains `E0101` and `Result` an ordinary identifier.

Under `--edition=m2` (RFC 0006 step 10 decision, accepted 2026-12-30), a
function may declare one `Copy`-bounded type parameter as
`fn name<T: Copy>(...) [-> type] { ... }` (`<T, U>`, a bound other than `Copy`
or explicit type arguments on a call are `E0201` by the parser). Type
parameter positions accept `T` and `Option<T>` and infer `T` by structural
agreement across arguments only (never from the return position). `Copy`
guarantees value copy only: `Result`/`()` substitutions and generic-body uses
of `T` in arithmetic, comparison, equality, boolean logic, unary operators,
`print`, `?`, `if`/`while` conditions, `match` scrutinees or concrete non-`T`
positions report `E1137`. Uninferable `T` is `E1138`; conflicting `T` types
or `Option` shapes across arguments are `E1139`. Generic bodies are checked
against `Copy` once, then each reachable `(function, T)` pair is
monomorphized into its own concrete function (repeated calls reuse it,
unused generic functions emit none) and checked by the ordinary rules.
Exceeding 1024 distinct instances is `E1140`. Under `--edition=m1`, `<` after
a function name is `E0201`.

**REQ-090.** In text output, a path that contains a backslash, a line feed
(U+000A), or a carriage return (U+000D) is written with those characters as
the two-character escapes `\\`, `\n`, and `\r`, in every text message a path
appears in: a diagnostic, a runtime trap, and a driver error. Each path is
escaped exactly once, even when one path is a prefix of another (a linker
detail may quote a scratch directory and the file inside it); the compiler
escapes the paths it knows before collapsing a tool's message and does not
escape the result a second time. Any other path is written unchanged. JSON
output is unchanged: the `file` field carries the path as a JSON string.

## How the compiler chooses a diagnostic

The phases run in this order: reading, lexing, parsing, declaration checks,
type checking. The first error found ends the build, so later errors are never
reported. Within declaration checks the order is: duplicate function names in
source order (including a function declared with the reserved builtin name
`print`); under `--edition=m2` then record declarations and record
layouts (`E1010` to `E1020`); then `main` existence; then the `main`
signature; then the parameter-count limit over every declaration; under
`--edition=m2` then parameter and return type resolution over every
signature (`E1011`); then, for each function in source order, parameter
duplicates followed by its body. The two per-function checks are therefore
interleaved: a type error in an earlier function is reported before a
duplicate parameter in a later one, and a duplicate parameter in an
earlier function is reported before a type error in a later one (B3).

A later syntax error is reported before an earlier declaration error even
when the declaration error is about a name the parser accepts only to produce
it: `fn print() {}` is parsed (the function name is accepted for this one
diagnostic) and then rejected with `E1003` only after the whole file parses,
so `fn print() {} fn main() { let x = ; }` reports the syntax error `E0201`.

For an expression, the type checker first checks the expression's own
operands and subexpressions left to right, then checks the result against the
expected type. A type mismatch is reported at the start of the whole
expression, not at an operand. An invalid operator reports at the operator
token, after both operands have been checked. A condition reports at the first
token of the condition expression. In a call, the callee name and the argument
count are checked before any argument expression: `f(missing)` with a wrong
number of arguments is `E1103`, and a call to an unknown function is `E1002`
before each argument is checked; only when the count matches are the
arguments checked left to right. By contrast, `print` in a value position
checks its own arguments first, so an undefined name inside it is `E1001`
before the `print` itself is rejected (B3).

## Examples

A type mismatch in text form:

```text
hello.rf:3:13: error[E1101]: type mismatch: expected `Int`, found `Bool`
  = reason: a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.
  = help: change the expression to produce `Int`, or change the expected type to `Bool`.
```

The same diagnostic in JSON form:

```text
{"diagnostics":[{"severity":"error","code":"E1101","file":"hello.rf","line":3,"column":13,"message":"type mismatch: expected `Int`, found `Bool`","reason":"a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.","help":"change the expression to produce `Int`, or change the expected type to `Bool`."}]}
```

A runtime trap is not a compile diagnostic and is always written in text form
([arithmetic.md](arithmetic.md) `REQ-056`):

```text
error: runtime trap: division by zero at div_zero.rf:4:14
```
