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
**REQ-002 (draft).** A variant is a named closed sum of named cases; each
case carries either no payload or one payload of a type. The case set is
fixed where the variant is declared.
**REQ-003 (draft).** Absence is represented by an explicit optional value,
not by a null value of the inner type.
**REQ-004 (draft).** `match` selects one arm by the value's shape or scalar
value. Matching on a closed variant or on `Bool` MUST be exhaustive; the
compiler rejects a `match` that misses a case and lists every missing case.
**REQ-005 (draft).** An arm that can never be selected is rejected, so a
stale branch cannot stay behind after a variant changes.
**REQ-006 (record part accepted for the M2 edition on 2026-12-30; scrutinee
part pending step 06).** The scrutinee is evaluated exactly once.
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
- **Remaining open.** REQ-002 to REQ-005 (closed variants, `Option`,
  `match` exhaustiveness and unreachable arms) belong to step 06; the
  heap-value half of REQ-007 belongs to RFC 0005 and step 07; visibility
  (`pub`) and modules belong to step 11.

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
