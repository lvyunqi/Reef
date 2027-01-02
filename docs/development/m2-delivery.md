# M2 implementation and evidence plan

**Draft for review.** Start with [design 0004](../design/0004-m2-library-and-client.md)
and [RFC 0008](../rfcs/0008-m2-library-and-client.md). The identifiers
below belong to that draft. They do not extend the M1 conformance table.
Use [the contribution rules](../../CONTRIBUTING.md) and record the owner
decision for each language or public tool change before implementing it.

## First working increment

The [quantity test](../../compiler/tests/quantity/mod.rs) adds one native
end-to-end test to the existing compiler job. Its
[27 rows](../../compiler/tests/quantity/cases.tsv) are fixed independently
of the compiler. A decimal-string reference checks the row answers.
A compiled [M1 program](../../compiler/tests/quantity/scalar.rf) computes
the output from byte inputs. The first passing [CI run](https://github.com/lvyunqi/Reef/actions/runs/52144930236)
used `b3791e0` on the proposal branch. Check the newest head separately.

This evidence establishes the comparison workload. Step 01 (source identity)
is implemented: `Token` carries a UTF-8 byte `Span` and `source.rs` provides
the `LineIndex` mapping offsets to the same one-based line and scalar column
as the lexer. Step 03 (edition and grammar) has begun: `lex_with_trivia()` returns the
tokens beside the whitespace runs and line comments between them, covering
every byte of the source in source order, and `reef build --edition=m1|m2`
selects one explicit profile per invocation (RFC 0008 accepted 2026-12-29;
`m1` stays the default). Seven M2 rules now change a stage: under
`--edition=m2` the parser accepts one trailing comma in a nonempty
parameter or call argument list (RFC 0007 REQ-006), requires the semicolon
on `return`, `break` and `continue` directly before `}` (REQ-003),
rejects a comparison directly inside another comparison without parentheses
(REQ-004, `E0206`), and parses `if` and blocks as expressions in every
value position (REQ-001), while the checker rejects a duplicate binding in the
same block and a `let` that shadows a parameter (REQ-005, `E1009`),
rejects a non-unit value discarded implicitly by an expression statement or
a discarded block tail and accepts the explicit `discard expr;` statement
that consumes it (REQ-002, `E1112`; `E1105` for a unit expression,
`E1111` for a `print`, and the reserved word `discard` is `E0201` as a
name), and checks a value `if` (REQ-001: a missing `else` is
`E1113` at the `if`, a branch of another type is `E1114` at its tail, a
branch that produces no value is `E1105`; a `return`, `break` or
`continue` branch joins no value, a discarded `if` keeps the statement
rules, a value block produces its tail and a unit block is `E1105`), and
treats parentheses as grouping only (REQ-011: `(print(1));` and `(g());`
are statements, `print(("x"))` accepts the grouped string argument, a
block-like `if` or block keeps its statement rule and semicolon rejection
through outer parentheses, and a non-call statement stays `E0202`), all
accepted 2026-12-29 and 2026-12-30, and adds records (RFC 0006 REQ-001,
REQ-006, REQ-007, accepted for the M2 edition on 2026-12-30: top-level
`record Name { field: Type, ... }` declarations with `record` a reserved
word and `.` lexed under M2 only, named construction
`Point(x: 1, y: 2)` checked in declaration order, read-only field
projections `p.x`, inline layout of `Int`, `Bool` and nested records,
whole-record value copy on `let`, assignment and call/return through
caller-owned storage, `E1010` to `E1014` for declaration/layout errors
and `E1115` to `E1121` for construction and projection errors, with
`E1101` for a same-shaped impostor and `E1108` for `print` of a
record) and closed sums, `Option` and exhaustive `match` (RFC 0006 REQ-002
to REQ-005, scrutinee REQ-006, and RFC 0007 REQ-009, accepted for `--edition=m2`
on 2026-12-30: `variant Name { Case, Case(Type), ... }`, `Variant::Case` and
`Variant::Case(v)` construction, `Option<T>` (`None`/`Some`), `match` over
variants, `Option`, `Bool` and `Int` with typed joins, coverage checked before
arm bodies (`E1124` at `match` naming every missing case, `E1123` redundant
arm, `E1125` wildcard on closed types, `E1126` unreachable arm after `_`),
declaration and shape codes `E1015`–`E1021`, pattern/match codes `E1122`
through `E1129`, and 8-byte tag + aligned payload layout passed and returned
via caller-owned storage), each paired with an unchanged M1
control; every other rule and diagnostic is shared. Step 02 (binding
and repair facts) is implemented:
`hir::Function` lists each resolved binding use with its `BindingId` and
kind, a test counts the scope visits on repeated names, and
`ast::Expr` carries its byte `Span` beside the M1 location. Structured
repair actions now cover `Append` and `Replace`: one end-of-file repair
(the `let` initializer whose literal type differs from the annotation
records the replacement and the owed `;` append) and one nested operand
repair (a unary operator's wrong-type operand records its literal
replacement) are recorded from the same data as their help sentences,
applied by tests, and rechecked. The remaining M2 steps below stay open;
the illustrative [library](../design/m2/quantity.rf.txt) and
[client](../design/m2/main.rf.txt) still require an M2 compiler.

## Implementation order

Each row gives a review boundary. Split a row further whenever a change
can be demonstrated independently. Do not stack unreviewed public changes.
The dependency column identifies the technical predecessor. The first two
steps can proceed with internal scope and normal review. New language and
tool behavior also needs the decisions listed below.

| Step | Depends on | Change and evidence to submit |
| --- | --- | --- |
| 01. Source identity | M1 | Add byte spans and line mapping beside current locations. Golden M1 diagnostics and trap columns survive tabs, CRLF, UTF-8 and EOF. |
| 02. Binding and repair facts | 01 | Resolve per-use binding IDs. Convert one EOF repair and one nested operand repair to [structured actions](../design/0003-structured-repair-actions.md). Apply emitted actions and recheck. Count resolution visits on repeated names. |
| 03. Edition and grammar | 01 | Add explicit profile selection and retain trivia. Pair every changed rule with an M1 control. Fix canonical formatting examples before bulk syntax changes. |
| 04. Scalar branches | 02, 03 | Type and lower value blocks and `if`. Reject implicit loss and chained comparison. Check single evaluation in both taken and skipped paths. |
| 05. Records | 04 | Resolve nominal types and field order, compute layout, pass and return a two-field record through AOT. Reject a same-shaped impostor and a cycle. |
| 06. Closed sums | 05 | Implemented 2026-12-30 (RFC 0006 REQ-002 to REQ-005, scrutinee REQ-006, and RFC 0007 REQ-009 accepted for `--edition=m2`): 8-byte tag + aligned payload layout, `Option<T>` (`None`/`Some`), `Variant::Case`/`Variant::Case(v)`, exhaustive `match` over variants, `Option`, `Bool` and `Int`, redundant/unreachable arm rejection, typed joins and AOT execution. Adding a case to `Reply` fails the old match at `match` (`E1124`, `Added` named) and leaves the old executable intact (`m2_closed_sums_and_exhaustive_match_through_aot`). |
| 07. Resource analysis | 04, 05 | Internal step implemented 2026-12-30 (no heap source syntax or RFC 0005 public memory rules exposed; those stay subject to their own decision record): `sema::resource` introduces root places and field projection paths (`PlacePath`), shared/exclusive `Loan`s (`LoanKind`), explicit resource CFG blocks and labeled edges (`Terminator::Goto`/`Branch`/`Return` with `EdgeKind`), forward fixed-point move state (`Uninit`/`Live`/`Moved`/`MaybeMoved`) and loan analysis (`analyze_graph`), per-scope reverse-declaration cleanup plans with `conditional` live-flag releases for `MaybeMoved`, and an independent `verify_resource_plan` checking type/layout consistency, terminators, exact release sets/order and zero leaks on `Return` paths. A test-only owner interpreter (`runtime.rs`, `#[cfg(test)]`) allocates unique `AllocId`s and records `OwnerEvent` traces so tests assert exact release order and balance without exposing heap APIs. Wired into the build pipeline (`sema::verify_hir_program` in `driver.rs`) for all checked functions. Tests: `sema::resource::tests::move_then_read_or_move_again_is_rejected_and_prior_move_is_reported`, `conditional_move_requires_reassignment_before_use_and_guards_release_with_live_flag`, `cleanup_order_is_reverse_declaration_order_and_reverse_init_order_on_return_and_drop`, `two_shared_reads_coexist_but_inout_after_read_and_read_after_inout_conflict`, `move_while_shared_loan_active_and_projection_loan_conflict_on_whole_root`, `inout_and_read_parameters_cannot_be_moved_out_take_parameters_can`, `partly_evaluated_call_propagation_releases_temp_then_a_in_reverse_order`, `loop_fixed_point_converges_and_break_continue_release_only_left_scopes`, `conditional_move_into_loop_header_converges_and_maybe_moved_loop_use_is_rejected`, `independent_verifier_catches_tampered_cleanup_and_layout_and_leaks`, `real_m1_and_m2_programs_pass_resource_verification_and_hir_lowering`. |
| 08. Typed failure | 06, 07 | Implemented for `--edition=m2` on 2026-12-30 (accepted under RFC 0006 `Result` and `?` decision, RFC 0007 `REQ-008`): built-in `Result<T, E>` (`Result::Ok`, `Result::Err`, tag 0/1) on function results and transient expressions, exhaustive `match` consumption, postfix `?` unwrapping `Ok` to `T` and returning `Err` to an enclosing non-`main` `Result<_, E>` return (no `main`, no `Option` propagation, no implicit error-domain conversion; explicit `match` translates), forwarding of identical `Result` returns/tails, and must-use rejection of storage, implicit discard, `discard` and `print` (`E1130`–`E1136`, 68 registered codes). Public ownership syntax stays with RFC 0005. |
| 09. Text and collections | 07, 08 | Implement checked allocation, UTF-8 views, decoding, arrays, slices and vectors under `--edition=m2` (call-scoped loans and `inout`/`take`/`move` accepted 2027-01-02 in RFC 0005 and RFC 0007 REQ-010). Run a single-file version of the quantity workload. |
| 10. Bounded functions | 05, 08 | Implemented under `--edition=m2` on 2026-12-30 (RFC 0006 step 10 decision, RFC 0008 `REQ-208`): `fn name<T: Copy>` with one `Copy`-bounded type parameter in `T`/`Option<T>` argument positions, structural argument-only inference, definition-time `Copy`-bound body check plus shared symbolic call unification (`Specializer::infer_template_call`) and shared concrete non-branch, branch-context, return/propagation and binding/case prechecks (`sema/check/generic/bound.rs`, `concrete.rs`, `branch.rs`, `returns.rs`, `bindings.rs`), AST monomorphization reusing repeated calls and omitting unused candidates (`MAX_GENERIC_INSTANCES` = 1024), native AOT comparison with concrete `choose_int`/`choose_bool`, and `E1137`–`E1140` (72 registered codes; M1 `CASES` unchanged at 143). |
| 11. Local modules | 06, 09 | Load an acyclic graph, validate exports and hidden fields, and build the two-file client without caching. Check every input against output aliasing. |
| 12. Source tools | 02, 03, 11 | Share check-only and inspection facts. Exercise partial and stale queries, formatter stability, discovery and exact reruns. |
| 13. Separate compilation | 10, 11 | Split objects, fingerprint public semantics and private layouts. Verify clean behavior before retaining any artifact. |
| 14. Bounded reuse | 12, 13 | Compare cold and warm builds, damaged entries and eviction. Record stage counts, disk and time. Preserve the clean path. |
| 15. Exit review | 01 through 14 | Replay v1, the private edit, the new error, the repair and the revert. Publish the exact revision, unresolved gaps and measurements. |

The first language PR after edition selection can be as small as

```text
fn fee(vip: Bool) -> Int {
    if vip { 0 } else { 10 }
}

fn main() {
    print(fee(true));
    print(fee(false));
}
```

Expect `0` and `10` on separate lines with status 0. Remove `else { 10 }`
and require a missing-value path diagnostic (`E1113`). Change `10` to
`false` and require a branch type error at that literal (`E1114`). Give
one branch a `return` to verify that it creates no join value. Run the
existing M1 fixtures with no edition flag in the same job. The slice
implements this example and its three counterexamples: the parser parses
`if` in every value position under M2, the checker reports `E1113`,
`E1114` and `E1105` for a value `if`, and code generation joins the
continuing branches in one block parameter
(`parser::tests::m2_edition_parses_if_expressions`,
`sema::tests::m2_edition_makes_if_an_expression`,
`parser::tests::m2_edition_parses_value_blocks`,
`sema::tests::m2_edition_checks_value_blocks`,
`sema::tests::m2_diverging_expressions_do_not_require_a_tail_value`,
`tests/cli.rs::edition_option_selects_a_profile`). Step 05 (records) is
implemented: nominal record declarations, field-order-checked named
construction and read-only projections, acyclic inline layout, value copy
of scalar-only records, passing and returning a two-field record through
AOT, same-shaped impostor rejection (`E1101`) and cycle rejection
(`E1013`) all land together
(`sema::tests::m2_records_resolve_nominal_types_and_layout`,
`sema::tests::m2_record_construction_checks_fields`,
`sema::tests::m2_record_cycles_are_rejected`,
`tests/e2e.rs::m2_records_pass_and_return_through_aot`,
`tests/e2e.rs::m2_nested_records_evaluate_fields_left_to_right`). The same slice also
lands the explicit `discard expr;` statement: `discard` is a reserved
word under M2, the statement is parsed and lowered to its own HIR node,
code generation emits the expression and drops its result, and a unit
expression is `E1105` while `print` is `E1111`
(`parser::tests::m2_edition_parses_discard_statements`,
`sema::tests::m2_edition_accepts_explicit_discard`,
`tests/cli.rs::edition_option_selects_a_profile`). The remaining
scalar-branch evidence, single evaluation in the taken and skipped paths, is
`tests/e2e.rs::m2_if_expression_evaluates_once_in_taken_and_skipped_paths`;
step 04 of the table is complete.

## Decisions before public changes

| Owner review | Required record | Blocks |
| --- | --- | --- |
| Workload and compatibility | RFC 0008, default edition and transition policy | 03 and milestone acceptance |
| Source syntax | Per-item decisions on [0007](../rfcs/0007-language-consistency-pass.md), grammar delta and migration examples | 03, 04 and formatter |
| Values and failure | Reconcile [0006](../rfcs/0006-m2-records-variants-matching.md) with nominal construction, closed patterns, result consumption, propagation and bounds (record REQ-001/REQ-006/REQ-007 and closed sums REQ-002 to REQ-005 are recorded as accepted for the M2 edition on 2026-12-30 in RFC 0006; `Result` and `?` recorded as accepted for the M2 edition on 2026-12-30 in RFC 0006; `Copy` function bounds recorded as accepted on 2026-12-30 in RFC 0006 step 10 decision) | 08 and 10 (05, 06, 08 and 10 bounds decided) |
| Ownership and runtime | Reconcile [0005](../rfcs/0005-m2-memory-and-values.md) with explicit transfer, loans, cleanup, UTF-8 and traps (call-scoped loans, `inout`/`take`/`move` spelling, text/byte/array/vector core types and intrinsics, four runtime trap causes, `Utf8Error` and non-unwinding status-70 traps recorded as accepted for `--edition=m2` on 2027-01-02 in RFC 0005 and RFC 0007 REQ-010; general references and user heap types stay open) | Public parts of 09 (07 internal part unblocked) |
| Module and tooling contracts | Module resolution, edition option, diagnostics, query schema, formatter, tests and persistent cache | Public parts of 03 and 11 through 14 |

Resolve conflicts in the decision records before changing the applicable
specification. Record the per-item grammar and diagnostic count changes,
fixture migration report and examples from the
[compatibility ledger](../design/m2/language.md#compatibility-ledger).
Keep the M1 guide usable. Add the M2 specification, guide, conformance
entries and changelog with the accepted behavior.

## Proposed acceptance matrix

Test labels in this table describe future evidence. The only existing
workload named here is the scalar baseline above. Each compile-fail
fixture pairs with a control differing only at the relevant boundary.

| RFC 0008 | Positive observation | Distinguishing failure or mutation | Evidence |
| --- | --- | --- | --- |
| REQ-200 | Original M1 fixture outputs and diagnostic fields unchanged | Same text in both editions, new keyword collision, mixed flags | CLI, grammar and migration table |
| REQ-201 | All 27 rows, including padded maximum | Empty, full-width digits, bad byte after long overflow | Quantity suite, byte trace |
| REQ-202 | At most input length byte reads, zero allocations in the parser | Long zeros, long nines, last-byte failure and embedded NUL | Runtime counters around the call only |
| REQ-203 | Construct in library, read through accessor, match `Option` | Private construction, same-shaped record, two optional fields returned where a result is required | Type checking and native round trip |
| REQ-204 | Subject increments a counter once, one arm prints | Add `Empty`, repeat a pattern, try an ignored result | Coverage bits, diagnostics and execution |
| REQ-205 | Two reads in a call, exclusive access in the next | Reverse argument order, use after conditional move, return a view | Binding IDs, flow edges and exact primary token |
| REQ-206 | Reverse release trace on return, propagation, loop exit and replacement | Fail growth and decoding separately, negative index and split scalar | Allocation ledger, output before trap, cause, location and status |
| REQ-207 | Direct imports and qualified public types | Cycle, missing direct import, private field and hidden public payload | Graph, export summary and diagnostics |
| REQ-208 | Two concrete and two generic calls agree | Mixed types, owner substitution, repeated and excess instances | Type tests, emitted instances and object sizes |
| REQ-209 | No-link check works without `cc`, complete revisioned query | Truncated body, stale dependent file and stale UTF-8 range | Tool subprocess, path snapshots and schema fixtures |
| REQ-210 | Exact emitted terminator edit rechecks | Two same-word edits at different spans, side-effectful range rewrite | Text/JSON parity, edit application and refusal tests |
| REQ-211 | Second formatting pass identical, test list stable | Interleaved comments, malformed source, one failing filtered test | Byte comparisons, parsed shape and captured streams |
| REQ-212 | Same output, traps and per-module objects on cold and warm builds | Private body, layout, added error, repaired caller and rollback | Paired graph builds and sentinel executable |
| REQ-213 | Reuse within budget, no extra files in clean mode | Interrupted writer, incompatible entry, concurrent readers, full directory | Stage events and retained versus peak bytes |
| REQ-214 | Both clients print exactly one expected line per ID | v2 changes only the empty-input line, v1 restored after revert | Native graph suite and external expected data |

### Three failure tests worth writing first

**Cleanup across a partly evaluated call.** Acquire owners A then B.
Evaluate a call whose first argument moves B, whose second argument
propagates failure, and whose last argument prints. The callee and last
argument never run. The temporary B releases once, then A. With success,
ownership reaches the callee. Add a conditional move and a reinitialization
to check the live flag. Pair each release with a unique allocation ID.

**A public change behind an unchanged name.** Prime the cache with the
v1 graph. Persist the executable bytes and permissions. Introduce `Empty`
without changing the exported function spelling. Both clean and cached
checks identify the same inner match. No object from a failed graph is
linked. The old executable remains unchanged. Restore coverage and
compare the v2 output, then revert and replay v1.

**Incomplete input at a multibyte boundary.** Put a multibyte identifier
before a missing terminator in a CRLF file. Check one-based scalar location
and the raw byte insertion separately. Reapply on the original revision
and recheck. Change only the imported signature, then reject the same
edit as stale. A recovered declaration never becomes an executable.

## Evidence and completion

- Run builds, checks, measurements and executable tests only in GitHub
  Actions. Inspect `repo-checks` and `compiler` on the precise PR head.
  Record the job and test name for every filled row. An earlier run,
  skipped target, planned test or placeholder cannot close a row.
- Require lexical and parse success explicitly in checker tests. Check the
  phase, code and position before counting a case. For every new failure
  path, pair an earlier and later error to establish precedence.
- Preserve separate clean and incremental results. Follow the
  [measurement method](../design/m2/tools-and-builds.md#measurement-decisions).
  Report a missing sample or inconclusive comparison. Keep performance
  claims conditional on semantic agreement.
- Repeat the add-case task with human and agent edits on the same revision.
  Record first-pass success, unrelated edits, repair rounds, context used,
  elapsed time and timeouts. Keep hidden controls, instructions and tool
  budgets fixed. A passing compiler suite alone measures no agent outcome.
- At exit publish one record per requirement with the decision link,
  exact specification section, fixture, expected result, observed result,
  commit, CI URL and unresolved limits. Confirm on the merged revision.
  Keep M2 open if an owner decision, graph execution, cleanup trace,
  cache comparison or required evidence remains missing.
