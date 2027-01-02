# RFC 0007: Language consistency pass before M2

- **Status:** Draft
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-27
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Pending

## Summary

M1 is frozen and the first M2 drafts (RFC 0005, RFC 0006) are open. This
draft records a language-design review that asks for one consistency pass
over the base syntax and semantics before M2 is built on it: expressions
and discarded values, semicolons, chained comparisons, shadowing, trailing
commas, type naming and conversions, and the error-handling and ownership
spelling the M2 drafts leave open. It is a draft: every requirement is a
proposal, and no M1 rule changes until the owner records a decision and the
follow-up RFCs or specification changes land.

## Motivation

The review was made against `main` after the review33 fixes and checked
every claim below against the specification and the compiler:

- `if` is a statement with type unit (semantics REQ-028), so a value chosen
  by a branch needs a mutable binding, `return`, or a duplicated tail. A
  program such as `fn max(a: Int, b: Int) -> Int { if a > b { return a; } b }`
  works, but `if a > b { a } else { b }` does not parse as a value.
- A block whose value is discarded accepts any tail expression (semantics
  REQ-027). `fn shipping_fee(vip: Bool) -> Int { if vip { 0 } 10 }` compiles
  and returns `10` for both inputs; the `0` is computed and dropped without
  a diagnostic.
- `return`, `break` and `continue` may omit the semicolon directly before
  `}` (grammar REQ-012), while `let` and assignment may not. The exception
  is small, but it splits one rule into two forms that error recovery and
  formatting must both know.
- Comparison operators share one precedence level and are left-associative
  (grammar REQ-015). `a == b == c` with three `Bool` values and
  `a < b == true` both type check today, as `(a == b) == c` and
  `(a < b) == true`; `a < b < c` is rejected with `E1104` because the
  comparison produces a `Bool` where `<` needs an `Int`, not because
  chaining is forbidden. A reader who expects `a == b == c` to mean "all
  equal" gets a different program.
- A `let` may shadow an outer binding, an earlier binding in the same block,
  and a parameter (semantics REQ-024). `let price = 100; let price = price - 10;
  let price = false;` compiles; `_` is an ordinary variable name, not a
  discard marker, so `let _ = 1; print(_);` compiles and prints `1`.
- Parameter lists and call argument lists reject a trailing comma
  (`fn f(a: Int, b: Int,) -> Int { a }` and `f(1, 2,)` are `E0201`).
- M1 has `Int`, `Bool` and unit only. RFC 0006 proposes `Option<T>` as a
  built-in closed variant and leaves `Result` out; its `Parsed` example
  carries `quantity: Option<Quantity>` and `error: Option<ParseError>`,
  which admits four states where a parse has two outcomes. RFC 0005 says the
  compiler infers a borrow at the call site and leaves explicit `&` syntax
  as an option, so a reader of `process(data);` cannot tell from the call
  site whether the value is read, written or moved.

These are design questions, not defects: each is a deliberate M1 choice or a
draft left open. The cost of deciding them grows once M2 records, variants,
ownership and a standard library depend on the answers.

## Scope and non-goals

Each item is a draft requirement. The items are independent enough to be
accepted or rejected separately; a later RFC may split them.

**REQ-001 (accepted for the M2 edition, 2026-12-29).** `if` is an
expression. Used as a value it MUST have an `else` branch and every
value-producing branch MUST have the same type; `return`, `break` and
`continue` MAY exit early and take no part in the type. An `if` used
where the value is discarded stays a statement and needs no `else`. A
missing `else` in value position is `E1113` at the `if` keyword, a
branch whose tail has another type is `E1114` at that tail, and a branch
that produces no value is `E1105` at its opening `{` or at its unit tail.
The rule applies under `--edition=m2` only; the M1 edition keeps `if`
a statement. Blocks follow the same value rule: under M2 a block
`{ ... tail }` is an expression in every value position, a value block
that produces no value is `E1105` at its opening `{` or unit tail, and a
block in a discarded or unit-expected position keeps the discarded rules
(a non-unit tail is `E1112`); `match` belongs to RFC 0006 and is not
implemented yet.

**REQ-002 (accepted for the M2 edition, 2026-12-29).** A non-unit value
MUST NOT be discarded implicitly. A statement position accepts a unit-typed
expression (a call to a function that returns nothing, `print`); a
value-typed expression there is rejected with `E1112` at the first token
of the discarded expression, with a help that names the legal fixes: bind
it with `let`, print it, remove it, or, when the enclosing function
returns the discarded type, return it (removing the function's tail if
that return would leave the tail unreachable). The rule covers an
expression statement, the discarded tail of an `if`, `while`, `loop` or
bare block, and the tail of a function body that cannot complete normally.
The rule applies under `--edition=m2` only; the M1 edition keeps
accepting a discarded non-unit value. The explicit `discard expr;`
statement consumes a non-unit value on purpose in the M2 edition: it is a
simple statement that ends with `;`, `discard` is a reserved word there, a
`print` inside it is `E1111`, and a unit expression is `E1105`. It also
MUST NOT bypass a future `Result`-style must-use rule.

**REQ-003 (accepted for the M2 edition, 2026-12-29).** One semicolon rule
covers statements: `let`, assignment, `return`, `break`, `continue` and
statement calls end with `;`; `if`, `while`, `loop` and blocks do not; a
block tail takes none. No automatic semicolon insertion and no line-based
rule. The rule applies under `--edition=m2` only; M1 keeps accepting the
omitted semicolon directly before `}`.

**REQ-004 (accepted for the M2 edition, 2026-12-29).** A comparison operator
MUST NOT be the direct operand of another comparison without explicit
parentheses: `a == b == c`, `a < b < c` and `a < b == flag` are rejected
with `E0206` at the second comparison operator, with a help that names the
grouping or the `&&` form. A help that suggests duplicating an operand MUST
NOT duplicate an expression with a call, because that would evaluate it
twice. The rule applies under `--edition=m2` only; the M1 edition keeps its
left-associated comparisons and its `E1104` result for `a < b < c`.

**REQ-005 (accepted for the M2 edition, 2026-12-29).** A `let` MUST NOT
declare a name already bound in the same block or shadow a parameter; an
inner block SHOULD warn when it shadows an outer binding. Reassignment
requires `let mut`. Different functions may reuse names. The rule applies
under `--edition=m2` only, rejected with `E1009`; the M1 edition keeps
accepting a `let` that hides a binding in the same block or a parameter.
The inner-block warning is not implemented yet.

**REQ-006 (accepted for the M2 edition, 2026-12-29).** Parameter lists and
call argument lists accept one trailing comma; the same rule applies to
future record, variant, array and `match` arm lists. The rule applies under
`--edition=m2` only; M1 keeps rejecting a trailing comma with `E0201`.

**REQ-007 (draft).** Integer types have fixed widths and named conversions:
no implicit narrowing, no implicit signed/unsigned mixing, checked overflow
by default with identical semantics in debug and release builds, and
explicit checked, truncating and wrapping conversions. `Int` stays the
default 64-bit signed type; `Int64` and `UInt` family names are decided
with the type RFC.

**REQ-008 (draft).** A fallible operation returns a closed result type with
two cases (success value, failure value) instead of a record of two
`Option` fields, so an illegal state cannot be constructed. The name
(`Result<T, E>`) and its generic or specialised form are decided with RFC
0006.

**REQ-009 (accepted for the M2 edition on 2026-12-30; closed matches
enumerate cases explicitly with no `_` escape, per `docs/design/m2/language.md`
item 009).** `match` is a value-producing expression (and may also stand as
a statement with unit arms) with exhaustiveness checked from the declared
case set (`E1124`), unreachable or redundant arms rejected
(`E1123`/`E1125`/`E1126`), one scrutinee evaluation and identical branch
types (`E1129` at the arm tail, `E1105` for a unit tail). A `_` arm is allowed
only as the final arm of a match on `Int`; closed variant and `Bool` matches
reject `_` outright (`E1125`) rather than accepting an implicit wildcard.

**REQ-010 (accepted for the M2 edition, 2027-01-02).** The call syntax for ownership operations is decided
explicitly: a plain call reads without a marker, while mutation and transfer
carry a visible marker (`&`, `move` or the owner's choice) and the function
signature states the same contract.

**REQ-011 (accepted for the M2 edition, 2026-12-30).** Parentheses affect
grouping only, never validity: under `--edition=m2` a parenthesised `print`
or call statement is accepted as the bare call is (`(print(1));`, `(g());`)
and a string literal wrapped directly in parentheses is still a direct
`print` argument (`print(("x"))`), while a block-like `if` or block keeps
its statement rule and semicolon rejection through outer parentheses. A
non-call expression statement stays `E0202`, and the rule applies under
`--edition=m2` only: the M1 edition keeps rejecting `(print(1));` as
`E0202` and `print(("x"))` as `E1109`.

**REQ-012 (draft).** An official formatter rule is defined before M2, and
formatting twice produces the same bytes.

Non-goals: changing any M1 rule before a decision; choosing the exact
keywords or grammar spelling; generics beyond what REQ-008 and REQ-009
need; packages, modules, concurrency and the foreign interface.

## Proposed design

The proposal is the consistency pass itself, not a settled design. Each
item below states the problem, the direction, and what stays open.

1. **Expressions.** Today only a block and an operator produce a value;
   `if`, `while`, `loop` and `match` (RFC 0006) are statements or a
   statement form. The direction is one rule: a construct used as a value
   must produce a value on every path, and a construct used as a statement
   discards nothing that carries information (REQ-001, REQ-002). This
   subsumes the "silent discard" case in the Motivation: `if vip { 0 } 10`
   becomes a rejected program whose help names `return 0;` or a value tail.
2. **Semicolons.** Replace the "omit before `}`" exception with one rule
   (REQ-003). Migration is mechanical: the parser's recovery already
   recognises a missing `;`, so the diagnostic can name the exact insertion.
3. **Comparisons.** Reject a comparison directly inside a comparison unless
   grouped (REQ-004). The parser already records the enclosing operator for
   completion, so the check is local; the help must not copy a call operand.
4. **Shadowing.** Reject same-block redeclaration and parameter shadowing,
   warn on inner-block shadowing (REQ-005). `let _` is not a discard marker
   today; if an explicit discard exists (REQ-002), it is a separate form,
   not a binding named `_`.
5. **Trailing commas.** Accept one in parameter and argument lists, and in
   every list RFC 0006 adds (REQ-006). The parser's argument loop already
   treats a trailing comma at end of file as a completion case; the change
   is to accept it before `)` as well.
6. **Types and conversions.** Keep `Int` as the default signed 64-bit type;
   add fixed-width and unsigned names, explicit conversions and a checked
   arithmetic rule with identical debug and release behavior (REQ-007).
7. **Error handling.** Prefer a closed two-case result over a record of two
   options (REQ-008), and make `match` a value expression with
   exhaustiveness and reachability rules (REQ-009).
8. **Ownership spelling.** Compare inferred-borrow-only calls with visible
   read/borrow/move markers (REQ-010) and require the signature to state the
   same contract.
9. **Parentheses and special forms.** Parentheses group only; special forms
   such as `print` are reduced where the grammar allows (REQ-011).
10. **Formatting.** One formatter with idempotent output, defined before M2
    code is written in bulk (REQ-012).

The order is a proposal: REQ-001 to REQ-006 are small, local changes to the
M1 grammar and checker that can be specified and implemented independently;
REQ-007 to REQ-010 belong with the M2 RFCs; REQ-011 and REQ-012 are
cross-cutting and can be decided in parallel.

## Alternatives considered

- **Do nothing.** M2 builds on the current rules; each M2 feature would then
  have to work around or restate them. The record of RFC 0005 and RFC 0006
  shows the questions already surface in the drafts.
- **Change everything at once.** A single rewrite of the grammar and checker
  before M2 would maximize breakage and make review harder. The proposal
  keeps each item separately decidable.
- **Keep `if` as a statement and add a separate ternary form.** Two forms
  for one concept; Rust, Kotlin and similar languages show one expression
  form is enough.
- **Warn instead of reject for discarded values and chained comparisons.**
  Warnings can be ignored; the review's goal is that a wrong program does
  not compile.
- **Keep same-block shadowing for Rust familiarity.** Shadowing is useful for
  `let x = x + 1;`; the proposal rejects same-block and parameter shadowing
  but leaves the question open for inner blocks, where a warning is proposed.

## Trade-offs and risks

- Every rejected program is a compatibility break for code that compiles
  today (pre-1.0). The review asks for the compatibility impact of each item
  to be listed before a decision.
- Rejecting implicit discard changes the meaning of existing M1 programs
  such as `if vip { 0 } 10`; the M1 specification and tests would need a
  coordinated change, not only a checker edit.
- Rejecting chained comparisons may reject a deliberate `(a == b) == c`
  written without parentheses; the diagnostic names the grouping, and the
  formatter can add it.
- Trailing commas and expression `if` add grammar surface; the grammar RFC
  must reserve any new keywords and keep the M1 diagnostics for the
  incomplete forms (the completion tests cover them).
- REQ-010 (ownership markers) adds syntax to every mutating or moving call;
  the alternative is the inferred borrow of RFC 0005. The trade-off is
  readability against brevity and must be measured on a real program.

## Verification

Each requirement needs a passing example, a rejected counterexample, a
checked repair where REQ-072 applies, and a statement in the specification
or the adopting RFC:

- REQ-001: `if` as a value with both branches; a missing `else` in value
  position is rejected (`E1113`); branches of different types are rejected
  (`E1114`); a branch that always returns takes no part in the join.
- REQ-002: a discarded value is rejected with a help that names the legal
  fixes; a unit call as a statement passes; `discard expr;` consumes a
  non-unit value, is a reserved word and rejects a unit expression with
  `E1105`.
- REQ-003: `return 1` without `;` before `}` is rejected with the insertion.
- REQ-004: `a == b == c`, `a < b < c` and `a < b == flag` are rejected;
  the parenthesised form passes; a call operand is not duplicated in the help.
- REQ-005: same-block redeclaration and parameter shadowing are rejected;
  inner-block shadowing warns; `let mut` reassignment passes.
- REQ-006: trailing commas pass in parameter and argument lists and in each
  M2 list form.
- REQ-007: narrowing and signed/unsigned mixing are rejected; checked,
  truncating and wrapping conversions are distinct operations; a trap on
  overflow is the same in debug and release.
- REQ-008: a record of two `Option` fields is rejected in favour of the
  result type; a result value cannot be used without matching it.
- REQ-009: a match missing a case is rejected with the case name (`E1124`
  at `match`); an arm after a wildcard or a wildcard on a closed type is
  rejected (`E1126`, `E1125`); the scrutinee runs once.
- REQ-010: a mutating and a moving call are distinguishable at the call site
  and a mismatched signature is rejected.
- REQ-011: a parenthesised expression has the same type and validity as
  the unparenthesised form: `(print(1));` and `(g());` are statements, and
  `print(("x"))` accepts the grouped string.
- REQ-012: formatting twice yields identical bytes, checked in CI.

Before a decision on each item, the review asks for three comparison
artifacts: the grammar production count and the diagnostic count before and
after the item, the list of M1 programs (from the fixtures and the diagnostic
corpus) the item rejects, and a small sample set of common human and model
miswritings (for example `a == b == c`, an `if` tail value in a statement
position, a shadowed parameter) checked to see whether the compiler names
the intended edit.

## Compatibility and migration

Pre-1.0. Items REQ-001 to REQ-006 and REQ-011 change rules that M1 programs
rely on, so each is breaking for the programs it affects; M1 programs that
do not use the affected shapes keep their behavior. Under M2 the grouping
rule accepts `(print(1));` and `print(("x"))` that M1 rejected, which
widens what is valid rather than changing the meaning of an accepted program.
The M1 specification, diagnostic corpus, repair table and conformance rows
are updated with each accepted item, and the CHANGELOG records the change.
REQ-007 to REQ-010 are M2 additions. No automated migration is planned; the
diagnostics name the edit.

## Decision

Pending for REQ-007 and REQ-012. The owner decides each item
separately or as a set, records the date and rationale here, and names
the RFCs that carry the accepted items (grammar, types, error handling,
ownership).

Accepted so far: REQ-001 (`if` as an expression: a value `if` needs an
`else` branch, `E1113`; its value-producing branches must have one type,
`E1114`; a non-value branch is `E1105`; a `return`, `break` or
`continue` branch takes no part in the join; a discarded `if` stays a
statement, and a semicolon after a bare statement `if` is `E0201`), REQ-002 (no implicit discard of a non-unit value,
`E1112`; the explicit `discard expr;` statement lands in the same edition,
`E1105` for a unit expression and `E1111` for a `print`), REQ-003
(semicolon on `return`, `break` and `continue` before `}`), REQ-004
(no chained comparison without parentheses, `E0206`), REQ-005 (no
duplicate binding in the same block and no parameter shadowing, `E1009`;
the inner-block warning stays out of this slice) and REQ-006 (trailing
comma) on 2026-12-29, under `--edition=m2` only, without a comment
period because no external users depend on the project. REQ-002 rejects a
non-unit value discarded by an expression statement or a discarded block
tail and the unreachable tail of a function body that cannot complete
normally under M2 with `E1112` at the discarded expression; a unit call,
`print` and a unit tail pass, the help names `let`, `print(...)`,
removal and, only when the enclosing function returns that type, `return`
with removing the function's tail when that return would leave the tail
unreachable, and `tests/cli.rs::edition_option_selects_a_profile` pairs
the two editions. The same edition adds the explicit `discard expr;`
statement: `discard` is a reserved word there (a name, expression or
`print` argument spelled `discard` is `E0201`), the statement ends with
`;`, its expression is checked as a value (a unit expression is `E1105`
and a `print` is `E1111`), and the implicit-discard and `E1103` helps
also name `discard expr;`; the parser and checker tests
(`parser::tests::m2_edition_parses_discard_statements`,
`sema::tests::m2_edition_accepts_explicit_discard`) and
`tests/cli.rs::edition_option_selects_a_profile` pair the editions. REQ-001 parses `if` in every value position under M2,
checks a value `if` with a missing `else` as `E1113` at the `if`, a
branch of another type as `E1114` at its tail, and a branch that produces
no value as `E1105`; a branch that always returns adds no join value, and
a discarded `if` keeps the statement rules (a non-unit branch tail is
`E1112`, and a semicolon after the `if` is `E0201`); the parser and
checker tests (`parser::tests::m2_edition_parses_if_expressions`,
`sema::tests::m2_edition_makes_if_an_expression`) and
`tests/cli.rs::edition_option_selects_a_profile` pair the two editions.
REQ-004 rejects `a == b == c` under M2 with
`E0206` at the second operator; `(a == b) == c` and `a == b && b == c`
pass, and `tests/cli.rs::edition_option_selects_a_profile` pairs the two
editions. REQ-003 rejects `return 1 }` under M2 with `E0201`
at the `}` and its help names the insertion; the M1 edition keeps accepting
it, and `tests/cli.rs::edition_option_selects_a_profile` pairs the two. The M2 edition accepts one trailing comma in a
nonempty parameter list or call argument list; `f(,)` and a second trailing
comma stay rejected, and the M1 edition keeps its `E0201` diagnostics. The
rule lives in the parser behind the edition, and
`tests/cli.rs::edition_option_selects_a_profile` plus
`parser::tests::m2_edition_accepts_one_trailing_comma_in_lists` pair the M2
acceptance with the M1 control. The M2 value expressions also share one
evaluation rule: a value `if` evaluates its condition once and only the
selected branch, and a value block evaluates its statements and tail once
(`tests/e2e.rs::m2_if_expression_evaluates_once_in_taken_and_skipped_paths`,
`tests/e2e.rs::m2_value_blocks_evaluate_and_yield_their_tail`).
REQ-011 (parentheses affect grouping only, never validity) is accepted for
the M2 edition on 2026-12-30, under `--edition=m2` only: `(print(1));` and
`(g());` are statements, `print(("x"))` accepts the grouped string
argument, a block-like `if` or block keeps its statement rule and semicolon
rejection through outer parentheses, and a non-call statement stays
`E0202`. The M1 edition keeps rejecting `(print(1));` as `E0202` and
`print(("x"))` as `E1109`. The parser and checker tests
(`parser::tests::m2_edition_grouping_preserves_statement_validity`,
`sema::tests::m2_edition_grouping_preserves_validity`),
`tests/cli.rs::edition_option_selects_a_profile` and
`tests/e2e.rs::m2_grouped_calls_are_statements_and_print_strings` pair the
editions.


REQ-009 (closed matching consistency) is accepted for the M2 edition on
2026-12-30 alongside RFC 0006 step 06, adopting the stricter
`docs/design/m2/language.md` rule that closed variant and `Bool` matches
enumerate every case explicitly (`_` is `E1125` there and no marked wildcard
syntax is introduced) and `_` on `Int` is the sole catch-all, with arms after
it rejected as `E1126`. Evidence:
`sema::tests::m2_match_coverage_unreachable_and_types` and
`tests/e2e.rs::m2_closed_sums_and_exhaustive_match_through_aot`.

- **REQ-010 (ownership call spelling) accepted for the M2 edition on
  2027-01-02.** On 2027-01-02 the owner instructed that this item proceed
  without waiting for a comment period during early development. Under
  `--edition=m2` the ownership spelling follows
  `docs/design/m2/ownership.md` and `docs/design/m2/language.md` item 010:
  a plain call passes a `Copy` value by copy or an `Owner` parameter by a
  shared read loan with no argument marker; `inout` marks both an exclusive
  parameter (`inout b: ByteBuffer`) and its exclusive call argument
  (`push_byte(inout b, 10)`); `take` marks an owning parameter
  (`take s: String`) and `move` marks its transfer argument
  (`consume(move s)`), as well as local binding moves (`let t = move s;`) and
  return moves (`return move s;`). `take`, `inout` and `move` are reserved
  words of the M2 edition: using them where an identifier is required is a
  syntax error (`E0201`), while the M1 lexer and parser keep treating all
  three as ordinary identifiers.
