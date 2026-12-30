# RFC 0006: Records, closed variants and pattern matching

- **Status:** Draft
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-26
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Pending

## Summary

M1 has three value types (`Int`, `Bool`, `()`) and no way to name a
compound value or to branch on which shape a value has. This draft proposes
the first M2 data types: nominal records, closed variants and an explicit
optional value, plus `match` with compile-time exhaustiveness. It follows
roadmap order 1 ("Value layout, records, closed variants, pattern matching")
and design 0002. It is a draft: the syntax shown is design notation, and the
grammar is decided by a later RFC.

## Motivation

- M1 forces every function to pass values separately (for example a
  quantity's value and a validity flag) and to encode failures as traps or
  sentinel integers. A library such as the quantity parser in design 0002
  needs a named result with a closed set of failures.
- An agent modifying a caller should be told which branches become
  incomplete when a variant is added. Only a closed variant with
  exhaustiveness checking gives that answer at compile time.
- Records and variants are the foundation for RFC 0005 (ownership and
  moves) and for the typed-failure order of M2; deciding their shape first
  keeps the later rules small.

## Scope and non-goals

**REQ-001 (records accepted for the M2 edition on 2026-12-30; variants, if
present, are step 06).** A record is a named product of named fields, declared
at the top level as `record Name { field: Type, ... }` where `Type` is
`Int`, `Bool` or a declared record name. Two records with the same fields
but different names are different types. Fields are immutable projections
(`base.field`): a field is never assigned directly, and a binding holding a
record value is mutable only when declared `let mut`, and then only the whole
record can be reassigned (`p = other;`). A record is constructed by naming
every field in declaration order (`Name(x: 1, y: 2)`); positional arguments,
omitted fields, repeated fields and fields written out of order are
rejected. A declaration list and a field list accept one trailing comma
(RFC 0007 `REQ-006`). Record names share one namespace with function
names (`E1010`), `record` is a reserved word under M2, and `.` is the
field-access token under M2; under M1 `record` stays an ordinary
identifier and `.` stays `E0101`, and no M1 diagnostic changes.
**REQ-002 (accepted for the M2 edition on 2026-12-30; spelling per
`docs/design/m2/language.md`: `variant Name { Case, Case(Type) }`,
constructors `Name::Case` and `Name::Case(v)`).** A variant is a named closed
sum of named cases; each case carries either no payload or one payload of a
type. The case set is fixed where the variant is declared.
**REQ-003 (accepted for the M2 edition on 2026-12-30).** Absence is
represented by the built-in closed variant `Option<T>` (`None` and `Some(v)`),
not by a null value of the inner type.
**REQ-004 (accepted for the M2 edition on 2026-12-30; wildcard rules per
`docs/design/m2/language.md`: `_` is allowed only as the final arm of an `Int`
match).** `match` selects one arm by the value's shape or scalar value.
Matching on a closed variant or on `Bool` MUST be exhaustive; the compiler
rejects a `match` that misses a case (`E1124`) and lists every missing case
at the `match` keyword.
**REQ-005 (accepted for the M2 edition on 2026-12-30).** An arm that can
never be selected (a repeated case, repeated literal value, wildcard on a
closed type, or any arm after an `Int` wildcard) is rejected (`E1123`–`E1125`,
`E1126`), so a stale branch cannot stay behind after a variant changes.
**REQ-006 (record and scrutinee parts accepted for the M2 edition on
2026-12-30).** The scrutinee is evaluated exactly once.
Sub-expressions of a matched value and of a record construction are
evaluated left to right, as M1 expressions are (REQ-015, REQ-016). For a
record constructor, its field values are evaluated once each in the order
written in the source, which must equal declaration order.
**REQ-007 (scalar records accepted for the M2 edition on 2026-12-30; the heap
move rule belongs to RFC 0005 and step 07).** A type whose fields are all
scalars (`Int`, `Bool`) or records of such scalars is copyable: binding it
with `let`, assigning a whole record to a `mut` binding, passing it as an
argument and returning it copy its value into the target's storage, so
mutating one binding never changes a copy. Any type that contains a heap
value moves according to RFC 0005 (step 07); heap types are not part of this
slice.

Non-goals for this RFC: syntax spelling (grammar RFC), generics and
parameterized types, visibility and modules, recursion through heap boxes,
methods or receivers, open (extensible) variants, and any runtime
representation shared with C. Layout is left to the implementation until a
foreign-interface decision requires it.

## Proposed design

Design notation only (the grammar RFC decides the spelling):

```text
type Quantity = record { value: Int }
type ParseError = variant { InvalidDigit, OutOfRange }
type Parsed = record { quantity: Option<Quantity>, error: Option<ParseError> }

match error {
    InvalidDigit => ...,
    OutOfRange => ...,
}
```

1. **Nominal types.** A type name introduces one record or variant. Field and
   case names are scoped to the type, so two records may both use `value`
   without ambiguity at a field access; the compiler resolves the field by
   the record type of the left side.
2. **Construction and access.** A record is built by naming its fields in the
   declaration's order (order is checked, not assumed). Field reads use a
   dot. A variant value names its case and, if the case has a payload, one
   value of the payload type.
3. **Optional value.** `Option<T>` is a built-in closed variant with two
   cases (`Some(T)` and `None`), so `match` on it is exhaustive by REQ-004 and
   no new pattern rule is needed.
4. **Patterns.** A pattern is a case name with a nested pattern for its
   payload, a field list for a record, a literal for a scalar, `_`, or a
   binding name. Nested patterns are checked against the payload type.
5. **Exhaustiveness.** Exhaustiveness is decided from the declared case set
   (and the two `Bool` values), not from a heuristic. When a case is added,
   every `match` that lacks a branch for it is reported with its location and
   the missing case names.
6. **Copy or move.** The scalar-only copy rule (REQ-007) keeps M1 code and
   integer records cheap; a record or variant that contains a string or
   array is owned and moves under RFC 0005.
7. **Diagnostics.** A non-exhaustive match, an unreachable arm, an unknown
   field or case, and a payload type mismatch each get a stable code in the
   existing `E` registry, a single source position and a help that names the
   missing case or field. Text and JSON renderers keep the M1 parity rule
   (REQ-073 to REQ-075).

## Alternatives considered

- **Keep M1 only.** Blocks the M2 library workload: failures would stay
  traps or sentinel integers, and adding a failure cannot point at callers.
- **Structural records only.** Two records with equal fields would be
  interchangeable; a field rename or meaning change would silently type
  check across modules. Nominal names give the "which callers change" answer.
- **Open variants (extensible errors).** Defer; an open case set cannot be
  checked exhaustively without a default arm, which defeats REQ-004.
- **Null instead of `Option`.** A null value needs a special rule at every
  access; an optional variant keeps one mechanism (match) for absence.
- **Warn on a non-exhaustive match.** A warning can be ignored; the roadmap
  requires a rejected program that names the missing branch.

## Trade-offs and risks

- More syntax and more reserved words. The list of new keywords is part of
  the grammar RFC and must not collide with M1 identifiers.
- Exhaustiveness checking is cheap for closed variants and `Bool`, but
  patterns over `Int` cannot be exhaustive; the grammar RFC must either
  require a wildcard arm for `Int` or restrict `match` on `Int` to a helper
  form.
- Rejecting unreachable arms can reject a defensive default arm; the
  alternative is to accept an explicitly marked wildcard. Recorded as an
  open question.
- Recursive types (a record holding the same variant) need an indirection
  rule that belongs to RFC 0005's heap decisions; until then a recursive
  declaration is rejected.

## Verification

Each requirement needs a passing example and a rejected counterexample in
`compiler/tests/diagnostics.rs` and `e2e.rs`, plus a statement in the M2
specification chapter:

- REQ-001: two same-shaped records are not interchangeable; field order is
  checked.
- REQ-002, REQ-004: a match missing one case is rejected with its name; a
  match with all cases passes; adding a case fails the old match.
- REQ-003: an `Option` value cannot be used as its inner type without a
  `match`.
- REQ-005: an arm after a wildcard is rejected.
- REQ-006: evaluation order of fields and of the scrutinee is observed by
  an effectful fixture, in the style of `order.rf`.
- REQ-007: a scalar record copies; a record containing a string moves.

Diagnostics must follow REQ-072: the help is a valid repair in context, and
text and JSON agree.

## Compatibility and migration

Pre-1.0: adding M2 is a minor-breaking change only in that new keywords may
become reserved. M1 programs that do not use the new words keep their
behavior and diagnostics. No migration is planned.

## Decision

Pending overall. The owner instructed on 2026-12-30 not to hold M2 work for
the 7-day RFC comment period, so each slice records its accepted items
explicitly rather than flipping the whole RFC to Accepted before variants,
`Option` and `match` land.

- **Records accepted for the M2 edition on 2026-12-30.** REQ-001 for
  records, REQ-006 for record construction evaluation order and REQ-007 for
  scalar-only records are adopted for `--edition=m2` by step 05 of
  `docs/development/m2-delivery.md`. Spelling follows
  `docs/design/m2/language.md` (M2 profile): `record Name { field: Type, ... }`,
  named construction `Name(field: value, ...)` with named-only record
  construction, postfix `.field` field access, one trailing comma in field
  lists and constructor field lists, and `record` as a reserved word of the
  M2 edition. Layout and calling convention follow
  `docs/design/m2/compiler.md`: fields are stored inline in declaration
  order with natural alignment (8 bytes for `Int`, `Bool` and records),
  scalars pass directly, and a record passes via caller storage and returns
  via a caller-owned hidden destination pointer. Recursive layouts are
  rejected (`E1013`), as are layouts exceeding 1024 fields or 65536 bytes
  (`E1014`). Records have no automatic operators, equality, condition
  conversion or printing (`E1108` for `print`).
- **Closed sums and matching accepted for the M2 edition on 2026-12-30.**
  REQ-002 to REQ-005 and the scrutinee half of REQ-006 are adopted for
  `--edition=m2` by step 06 of `docs/development/m2-delivery.md`, using the
  `docs/design/m2/language.md` grammar rather than the design notation above:
  `variant Name { Case, Case(Type), ... }`, constructors and case patterns
  `Variant::Case` and `Variant::Case(x)` (payload position in this slice;
  destructure a record payload with ordinary projections in the arm body,
  per `language.md`), built-in `Option<T>` with cases `None` (tag 0) and
  `Some` (tag 1), and `match scrutinee { pattern => { ... }, ... }` producing
  a value or used as a statement. Patterns are literal (`true`/`false`,
  `Int` literals with optional `-`), `_` (only as the final arm of an `Int`
  match), or a case path with at most one identifier binding for its payload.
  Bare catch-all binding patterns, nested patterns, guards and `_` on closed
  variants or `Bool` are rejected. Patterns and coverage are checked before
  arm bodies: missing cases are `E1124` at `match` naming every missing case
  in declaration order; duplicate cases/literals are `E1123` at the later
  pattern; `_` on closed types is `E1125`; unreachable arms after `_` on `Int`
  are `E1126` at their pattern; mismatched pattern types are `E1122` and
  payload binding shape errors `E1127`. Declaration/layout codes are `E1015`
  (duplicate case), `E1016` (`Option` name), `E1017` (constructor payload
  shape), `E1018` (variant type name as value), `E1019` (unknown case), `E1020`
  (recursive layout through variants or `Option`), `E1021` (unresolved
  `Option<T>` inner type), shared `E1010`/`E1011`/`E1014`, and match codes
  `E1128` (unit scrutinee or invalid qualifier), `E1129` (arm type mismatch)
  and `E1105` (unit arm in a value position). Layout is an 8-byte tag at
  offset 0 plus 8-byte-aligned payload storage at offset 8; variants and
  `Option` of scalars copy like scalar records and pass/return through
  caller-owned storage.
- **Result and propagation accepted for the M2 edition on 2026-12-30.**
  RFC 0007 `REQ-008` and the typed-failure rules of
  `docs/design/m2/ownership.md#expected-failure`,
  `docs/design/m2/language.md` (ledger item 008, grammar delta and type and
  name rules) and `docs/design/m2/compiler.md` (private layout and
  diagnostic policy labels `UnusedResult` and `ErrorDomain`) are adopted
  for `--edition=m2` by step 08 of `docs/development/m2-delivery.md`:
  built-in `Result<T, E>` is a closed variant with cases `Ok` (tag 0) and
  `Err` (tag 1), written `Result<T, E>` in return-type annotations only
  (`T` storable and non-unit, `E` a named, user-declared closed variant);
  constructors `Result::Ok(v)` and `Result::Err(e)` take both type
  arguments from the expected return/tail result type (otherwise
  `E1135`); postfix `?` unwraps `Ok(v)` to `T` or returns `Err(e)` from an
  enclosing function returning `Result<_, E>` with the identical `E`
  (`E` never converts implicitly; error translation uses an explicit
  `match`). A `Result` value is consumed only as a `match` scrutinee, the
  operand of `?`, or a forwarded `return`/tail of the identical `Result`
  type (through parentheses, value blocks and continuing `if`/`match`
  branch tails); storing it in a `let`, parameter, field, payload or
  `Option` element is `E1130`, discarding it implicitly, with `discard` or
  into `print` is `E1131`, `?` on a non-`Result` (including `Option`) is
  `E1132`, `?` in `main` or a non-`Result`-returning function is `E1133`,
  and a differing error domain is `E1134`. Invalid `Result` type
  arguments (`E` not a user-declared closed variant, or `T` `Unit` or a
  `Result`) are `E1136`. Layout is an 8-byte tag plus the 8-byte-aligned
  larger payload and passes/returns via caller-owned storage like other
  variants. The registry grows to 68 codes (`E1130`–`E1136`), all
  M2-only, while M1 keeps `?` unlexed (`E0101`), `Result` an ordinary
  identifier and `fn Option`/`fn Result` names valid.
- **Remaining open.** The heap-value half of REQ-007 belongs to RFC 0005
  (public ownership syntax remains unimplemented); module-qualified
  paths `module::Type::Case` and `pub` belong to step 11.

## Acceptance record (M2 step 05)

- `parser::tests::m2_edition_parses_record_declarations`,
  `parser::tests::m2_edition_parses_record_construction_and_fields` and
  `lexer::tests::m2_edition_lexes_dot_and_m1_rejects_it`: grammar and M1
  controls (`E0201`, `E0101`, `record` ordinary name in M1).
- `sema::tests::m2_records_resolve_nominal_types_and_layout`,
  `m2_record_declaration_errors_are_reported`,
  `m2_record_cycles_are_rejected`, `m2_record_field_limit_is_enforced`,
  `m2_record_size_limit_is_enforced`,
  `m2_record_construction_checks_fields`,
  `m2_record_field_access_and_print_are_checked`,
  `m2_record_operators_and_type_names_are_checked` and
  `m2_record_values_copy_and_assign_as_a_whole`: nominal types, field
  order, cycles, limits and every record code (`E1010` to `E1014`,
  `E1115` to `E1121`, plus `E1101` for same-shaped impostors and
  `E1108` for `print` of a record).
- `tests/cli.rs::edition_option_selects_a_profile` and
  `tests/e2e.rs::m2_records_pass_and_return_through_aot`,
  `m2_nested_records_evaluate_fields_left_to_right`,
  `m2_records_flow_through_loops_ifs_and_returns` and
  `m2_record_traps_stop_field_evaluation_in_order`: AOT pass/return of a
  two-field record, copy semantics, left-to-right field evaluation and
  trap ordering.
- `tests/diagnostics.rs::every_registered_code_is_exercised`: every new
  code is exercised through the binary under `--edition=m2` (and `E1108`
  is now covered, while still unreachable in M1; the gap note in
  `docs/spec/conformance.md` is updated).


## Acceptance record (M2 step 06)

- `lexer::tests::m2_edition_lexes_double_colon_and_fat_arrow`,
  `parser::tests::m2_edition_parses_variants_options_and_match`: M2 lexing of
  `::` and `=>`, `variant` and `match` syntax, and M1 controls (`E0201` at
  `variant` and the second `:`; `variant`/`match` ordinary identifiers in M1).
- `sema::tests::m2_variants_resolve_layout_and_option`,
  `sema::tests::m2_variant_declaration_and_construction_errors` and
  `sema::tests::m2_match_coverage_unreachable_and_types`: layout, tags,
  `Option<T>`, declaration and construction errors (`E1010` to `E1021`),
  coverage, unreachable arms and arm joins (`E1122` to `E1129`, `E1101`,
  `E1105`, plus stale-match failure when a case is added).
- `tests/cli.rs::edition_option_selects_a_profile` and
  `tests/e2e.rs::m2_closed_sums_and_exhaustive_match_through_aot`,
  `m2_match_scope_and_diverging_arms_through_aot`: AOT native execution of
  variants, `Option`, nested `Int`/`Bool` matches, one-evaluation scrutinee,
  single-arm execution, payload scoping and the add-case stale client check
  leaving the previous executable intact.
- `tests/diagnostics.rs::every_registered_code_is_exercised`: the registry
  grows to 61 codes, all documented in `docs/spec/diagnostics.md` and every
  new code is exercised through the binary under `--edition=m2`.

## Acceptance record (M2 step 08)

- `lexer::tests::m2_edition_lexes_question_mark_and_m1_rejects_it`,
  `parser::tests::m2_edition_parses_result_types_and_question_mark`: M2 `?`
  token, `Result<T, E>` annotations and nested closing `>`, and M1 controls
  (`?` `E0101`, `Result` ordinary identifier and `fn Result()` legal).
- `sema::tests::m2_result_types_constructors_and_match`,
  `m2_propagate_question_mark_checks_and_types`,
  `m2_result_consumption_and_propagation_errors` and
  `m2_result_type_argument_and_layout_errors`: every `E1130`–`E1136`
  failure path and precedence rule, with positive controls.
- `tests/e2e.rs::m2_result_and_question_mark_through_aot`,
  `m2_question_mark_propagates_errors_with_exact_order_and_leaves_no_partial_output`,
  `m2_error_translation_uses_explicit_match`: native AOT execution of
  `Result` match consumption, `?` success/error edges, explicit error
  translation and left-to-right side-effect ordering.
- `tests/diagnostics.rs::every_registered_code_is_exercised`: the registry
  grows to 68 codes (`E1130`–`E1136` documented and exercised through the
  binary under `--edition=m2`).

## Decision (M2 step 10 bounded `Copy` functions)

Accepted for `--edition=m2` on 2026-12-30 as the bounded-functions slice of
`docs/development/m2-delivery.md` step 10, reconciling RFC 0006 with the
"Values and failure" bounds item, `docs/design/m2/compiler.md`
(`### Generic functions`) and RFC 0008 `REQ-208`. The "generics and
parameterized types" non-goal above is narrowed **only** for this one form:

- A function may declare exactly one type parameter bounded by `Copy`:
  `fn name<T: Copy>(...) [-> type] { ... }`. More than one type parameter,
  any bound other than `Copy`, missing `: Copy` and explicit type-argument
  lists on calls are rejected with `E0201` by the parser (`Copy` is the
  bound name, not a new statement keyword). Under `--edition=m1`, `<` after
  the function name stays `E0201`.
- Only `Copy` types can substitute for `T`: `Int`, `Bool`, scalar `record` and
  `variant` layouts and `Option` of a `Copy` type (subject to existing layout
  limits). `()` and `Result` are never `T`. Heap-owning substitutions
  (`String`, buffers, arrays of owners) belong to RFC 0005 and fail `E1137`.
  Parameter positions may write `T` or `Option<T>` (nested `Option` allowed);
  a non-`T` parameter keeps its ordinary concrete type. Return position may
  be `T` or `Option<T>` (or a concrete non-generic return type). Any
  `Result<..., ...>` position mentioning `T` in a parameter or return type,
  and any `Result` or unit argument inferred for `T` (for example `id(r)`
  where `r: Result<Int, E>` or `id(unit_fn())`), fails `E1137`.
- Inference is by structural agreement of all argument types at positions
  mentioning `T`, with no inference from the return position and no
  expression-level `<...>` syntax (`choose(1, 2, true)`). Non-generic
  positions of a call are still type-checked normally (`E1101`).
- The generic body is checked against the declared `Copy` bound once before
  instantiation: `Copy` guarantees value copy, not arithmetic, equality,
  ordering, boolean logic, `print`, `Bool` truthiness or a closed pattern set.
  Applying `+`, `-`, `*`, `/`, `%`, `<`, `>`, `<=`, `>=`, `==`, `!=`, `&&`,
  `||`, unary `-`/`!`, `?`, `print(...)`, `if`/`while` conditions or `match`
  directly on a `T`-typed scrutinee (matching an `Option<T>` value against
  `Option::Some(v)`/`Option::None` stays allowed: it inspects only the
  built-in container tag, never `T` itself), or passing/binding a `T`-typed
  value where a non-`T` concrete type is required, is `E1137` (even when all
  eventual instantiations would be `Int`).
- A call whose `T` cannot be uniquely inferred from its arguments is `E1138`
  (`CannotInfer`), and a call whose `T`-positions disagree on a concrete type
  (for example `choose(1, true, true)`) is `E1139`. A generic `main` is still
  rejected by the ordinary `main` signature rule (`E1006`).
- Monomorphization runs on the AST before ordinary type checking and lowering:
  each reachable `(generic definition, concrete T)` pair emits at most one
  concrete function (repeated calls reuse it; unused generic functions emit
  nothing), and instance bodies and call arguments are then checked by the
  ordinary checker and lowered by the existing backend. Non-generic functions
  keep their source order; instances follow deterministically. At most 1024
  distinct generic instances per program (`MAX_GENERIC_INSTANCES`), rejected
  at the 1025th before expanding it (`E1140`). This bounds type-changing
  recursion (for example `f(x)` calling `f(Option::Some(x))`) as well as
  fan-out from distinct types.
- Registry grows from 68 to 72 codes (`E1137`–`E1140`, M2-only), documented in
  `docs/spec/diagnostics.md` and exercised under `--edition=m2`; M1 `CASES`
  stays at 143. Multi-parameter generics, non-`Copy` bounds, generic record or
  variant declarations, trait resolution and explicit call-site `<...>`
  remain non-goals.

## Acceptance record (M2 step 10)

- `parser::tests::m2_edition_parses_copy_bounded_generic_functions` and
  `m2_generic_function_syntax_rejects_bad_bounds_and_arity`: M2 `<T: Copy>`
  syntax and M1 `E0201` control, plus bad bound and multi-parameter rejections.
- `sema::tests::m2_bounded_choose_infers_and_reuses_instances_and_skips_unused`
  and `m2_bounded_functions_enforce_copy_bound_inference_and_instance_limit`:
  structural `T` inference (`T` and `Option<T>`), instance reuse, omission of
  unused candidates, definition-time `Copy` bound checks (`E1137`),
  `CannotInfer` (`E1138`), mixed/structural mismatch (`E1139`) and the
  1024-instance cap (`E1140`), plus ordinary `E1101` on non-generic parameters.
- `codegen::tests::bounded_generic_instances_match_concrete_functions_and_reuse_repeats`:
  two concrete `choose` instances from three calls, determinism and byte
  comparison against hand-written concrete functions.
- `tests/e2e.rs::m2_bounded_choose_matches_concrete_functions_through_aot`:
  native AOT execution comparing `choose<T: Copy>` with hand-written
  `choose_int`/`choose_bool` on the same calls, plus record substitution and
  unchanged M1 rejection.
- `tests/diagnostics.rs::every_registered_code_is_exercised`: registry grows to
  72 codes (`E1137`–`E1140` documented and exercised through the binary under
  `--edition=m2`); M1 `CASES` stays 143.
