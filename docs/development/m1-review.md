# M1 milestone review

This page records the M1 baseline at the revision it names, as the
[delivery plan](roadmap.md) requires: each M1 order is checked against its
completion evidence, and the open gaps are listed explicitly. It records
state, not new decisions. Behavior and rule text remain in the
[specification](../spec/README.md) and the
[conformance table](../spec/conformance.md); this page only points at them.

## Baseline

- Repository `lvyunqi/Reef`, branch `main`.
- Reviewed revision: `f2ae8dff1b2fedae827d094dd7676e5e62390866`
  (PR #180, "docs: add a traceable task set to the M1 guide").
- Scope: M1 as frozen in the [specification index](../spec/README.md). M2 work
  in the delivery plan is proposal only and is not part of this review.
- Evidence rule: a claim below cites a test that runs in the `compiler` job
  of the [CI workflow](../../.github/workflows/ci.yml), a conformance row, or
  a repository check in the `repo-checks` job. Local run output is not
  cited. A green run is named by its run or job link; this page records no
  such link, so it makes no statement about the current CI result of the
  reviewed revision. Check the run for the exact revision instead of
  trusting this page.
- Everything above the maintenance note is frozen at that revision. Later
  changes are recorded only in the note, so a reader can tell frozen evidence
  from current state.

## M1 orders against their completion evidence

| Order | Completion evidence required | Where that evidence lives |
| --- | --- | --- |
| 1. Audit reported diagnostic cases against `REQ-071` and `REQ-072` | Each confirmed defect has a minimal reproducer, a nearby control, text and JSON coverage and a checked repair | The diagnostic corpus in [diagnostics.rs](../../compiler/tests/diagnostics.rs) plus the sema and parser cases named by [conformance](../spec/conformance.md) rows `REQ-031`, `REQ-032`, `REQ-071`, `REQ-072`. The corpus has no control or repair field, so a repaired program is checked where a test builds one; the corpus proves the first diagnostic, not that every confirmed defect carries all four forms |
| 2. Track coverage exceptions and supported targets | Each rule maps to a concrete test or an explained gap; unsupported hosts, link-time variation and `E1108` stay visible | [Conformance](../spec/conformance.md) maps all 78 rules and its "Gaps" section explains the four exceptions |
| 3. Establish separate Rust and Reef build measurements | Run links, inputs, cold and unchanged results, disk use and known noise sources | The `compiler` job's Rust build summary and the [Reef AOT measurement](builds.md). Cold and unchanged builds are compared only on a manual run; ordinary push and pull-request runs record one cache state. The run and artifact remain the record |
| 4. Check the guide against fixtures and capture a repeatable task set | A reviewer can trace each sample, diagnostic and result to the relevant CI evidence | The [guide's task set](../guide.md) and the `repo-checks` validation in [check_repo.py](../../scripts/check_repo.py). At the reviewed revision the check proved that each named fixture and `#[test]` existed and, when the named test had exactly one literal `assert_ran(&run, 0, "...")` call, that each listed value not containing `...` appeared in that literal in order as a substring; it did not bind a fixture to a loader call or require exact bytes, and the `No stdout` row convention did not exist yet. Rows that depended on the test's own comparison, and the trap row whose test used `assert_trapped` rather than `assert_ran` (`div_zero.rf`), were checked for existence only and read by hand. It reads source text only, so whether those tests exercise the rules they cite, and the repair step of the diagnostic row, are checked by reading the tests |

The checks each order relies on run in CI, so the review does not rest on a
one-time manual check of the recorded revision: breaking a fixture or a test
name fails `repo-checks`, and so does a compared, non-ellipsis fragment that
the frozen checker could no longer find in order — a value on a row whose test
had one literal `assert_ran(&run, 0, "...")` call, matched in order as a
substring — while a row the checker skipped, such as the `assert_trapped` trap
row, was checked for existence only; a shorter fragment that is still found in
order passes that check, and the current byte comparison is a later change.
Breaking behavior fails the `compiler` job's suites. What
runs, and when, is set by the workflow: the `compiler` job runs on pushes to
`main`, pull requests that target it and manual dispatch, a superseded run
can be cancelled, and the cold/unchanged comparison runs only on a manual
dispatch. `repo-checks`
checks that a named test exists and reads its source text; it does not check
that the test exercises the rule it is cited for, and it cannot see an
attached fixture's semantics.

## Open gaps

These are the known gaps at this revision. They are deliberate limits or
unverified areas, not accepted defects; each states what is missing and how
it is kept visible.

| Gap | What is not verified | How it stays visible |
| --- | --- | --- |
| Hosts other than Linux x86-64 | No Reef backend, no end-to-end run, and the non-Unix `REQ-081` same-file branch is never executed | [Conformance](../spec/conformance.md) gap rows for `REQ-083` and `REQ-081`; the driver reports an unsupported-host error on such hosts |
| Link-time determinism | Final ELF bytes depend on the system linker and may embed timestamps; the object comparison also fixes the target ISA and the input path, so a different CPU or input path is outside the claim | [Conformance](../spec/conformance.md) `REQ-088` gap row; only the object bytes are compared, in `codegen::tests::the_object_is_identical_for_identical_source` and `tests/e2e.rs::req_088_object_bytes_are_identical_across_processes`, both with one input path on one host |
| `E1108` | Unreachable in M1 because `print` accepts only string literals, `Int` and `Bool`: a unit-valued argument is rejected as `E1105` and a nested `print` as `E1111` before any argument could reach this code | [Conformance](../spec/conformance.md) gap row; the code stays registered for future types |
| Reef build measurement is observational | No performance threshold, no regression gate, no comparison across runner images | [build guide](builds.md) "Limits of these numbers"; the step records numbers and fails on behavior, on a summary it cannot render and on a record set its aggregation rejects, not on speed |
| Report evidence is not maintained by a tool | No check validates every gap explanation, the provenance of each cited source, or the conclusions drawn here | `repo-checks` resolves documentation links, checks the guide's requirement references, and validates the guide's task set; a stale gap paragraph or a wrong conclusion is caught in review |
| Sources outside the repository | Nothing; the review cites only tracked files and CI runs | The conformance check requires every rule's evidence to name a test that exists |

## Traceability floor at this revision

The floor below is the one the baseline used. The guide's task set
check at that revision compared one asserted stdout literal per test with the
row's expected values by ordered substring search, so a row could name an
abbreviated value and could not bind a fixture to the test that loads it.
The corpus count was asserted in
`tests/diagnostics.rs::every_registered_code_is_exercised`; at that revision
the corpus table held 137 cases over 26 codes, `E0204` and `E0205` were
exercised by their own tests, and `E1108` was excluded because it is
unreachable, so 28 of the 29 registered codes were exercised.

## Maintenance note

This note is not part of the frozen review. It records changes that came
after the baseline, so a reader can see why a paragraph above may no longer
describe current behavior, and it makes no claim about the reviewed
revision.

- `repo-checks` now reads Rust source through one tokenizer and enforces the
  guide's task set more strictly: at least eight rows, four cells per row,
  every named fixture present, every named `#[test]` declared in the named
  file, expected bytes decoded with the M1 escapes and matched exactly
  against the literal asserted on the same loader result variable, and a
  `No stdout` row whose named test loads its fixture. The traceability
  checks in `compiler/tests/diagnostics.rs` also verify that every cited
  test is declared and that a fixture is attributed only to a test whose
  body loads it. Both scans read a supported source pattern, not a proof
  of execution: they skip nested `fn` items, closures, `async` futures,
  `if false` branches, disabled `#[cfg]` statements and macro token trees,
  and a loader whose name slot is not a whole literal makes the body
  untrusted. Python's ownership scan is a lexical model, not a Rust
  compiler: it installs a simple `let` binding after scanning its
  initializer, shadows names bound by a pattern `let`, splits a
  conditional or loop header from its body by whether the header
  expression has a completed value, keeps a `match` arm's guard out of
  the pattern bindings so it reads the outer scope for names the pattern
  does not bind, clears a name at an assignment target (a plain or field
  write, an index place, or a grouped or destructuring tuple/array target),
  walks a `let` chain left to right so a binding applies to later conjuncts
  and the body, and credits a
  loader only when its call is the whole initializer (recheck24 P2-08
  through P2-11, recheck25 P2-08 through P2-11, recheck27 P2-11 through
  P2-15, recheck28 P2-12 through P2-17). Both scanners read the versioned XID
  table `scripts/xid_ranges.txt`, treat a raw identifier by its plain name,
  parse labeled blocks, ranges and qualified paths inside a condition, and
  read a block tail after a control statement. The Rust traceability check records only which fixtures a test
  body loads and marks a body unsupported for an unreadable item boundary
  or name slot; it does not track assertion ownership. Forms outside these
  handled shapes can still receive credit, so neither scan proves that a
  test asserts the row. That a test builds and runs at all is established
  by the test run, not by these scans.
- The diagnostic corpus has grown since the baseline; its count is asserted
  in the same test, so the current number is read from there rather than
  from this page.
- The measurement described in [build guide](builds.md) now binds each
  `report.json` to its attempt index, revision, compiler digest, runner
  variables and inputs digest, lists and uploads the planned `attempt-N`
  records through a manifest, and decodes `/proc/self/mountinfo` escapes
  before matching a mount. The complete-set rule applies when the
  measurement step succeeded; after a failed measurement the guide describes
  which canonical record files are retained (recheck23 P2-09, P3-02). At the
  reviewed revision the aggregation globbed `attempt-*/report.json` and
  summarized whatever reports were present, with no check of the record
  set; the binding and set validation are later changes.
- A second independent review at `4958e90` (the diagnostic-system and
  completion pass that followed the earlier recheck cycles) reported six P2
  findings and one P3: a nested call completion counted one closing `)`
  twice, equality operands were treated as `Bool`, an outer call slot
  overrode an inner operator's operand requirement, a shadowing `let` was
  invisible to the parser, removing a `return` value still asked for its
  parenthesis, `main` signature help ignored calls in other functions, and
  generated sample names could repeat. They were fixed in #274 (`15d43db`),
  #275 (`816a5b2`), #276 (`274b094`), #277 (`4578b0e`), #278 (`d1641fc`) and
  #279 (`d5dd1b4`); the `main` branch at `d5dd1b4` passes `repo-checks` and
  `compiler` (lib 134, cli 43, diagnostics 50, e2e 87 tests, all passing) in
  the CI run for that revision. At that revision the checker-side constraint
  stack and the parser's syntactic type view were still separate
  implementations of the equality rule; a shared rule table and structured
  repair actions were still open (the review's tasks 8-10).
- The follow-up pass after `4958e90` (#281 to #291) made the shared operator
  rule table real: `HType` now owns `from_declared`, `binary_result`,
  `binary_operand` (with `Unit` marking `==`/`!=`) and `unary_result`, and
  both the parser's syntactic view and the checker call them. The repair
  table in `compiler/tests/diagnostics.rs` applies explicit source edits,
  asserts every diagnostic field against both renderings and re-checks the
  edited program and a control; 21 rows, including the reopened cases.
  Reopened findings were fixed: an equality sibling whose type is unknown,
  any bool-returning sibling (literal, parameter, local binding or call),
  a unit tail `main()` in another function, a comparison whose result
  conflicts with the enclosing call slot or annotation, and a nested
  operator conflict inside a `Bool` condition. The last CI run cited above
  shows the test baseline as it was at `d5dd1b4`; test counts for later
  revisions are read from the run of each revision. Structured repair
  actions and the diagnostic-context merge remain open and are not claimed
  here.
- The review30 pass added the parser's assignment target constraint and
  constraint origin, fixed nested condition results and nested
  trailing-comma completion order, ended the binding-mismatch help with a
  period, made the parameter limit constant shared through `ast` and made
  an end-of-file parameter list at the limit name the removal while
  keeping each syntax position's message, hid the repeated `main`
  declaration lookup from the other-function walk, and read the binary
  operand rule from `HType` in the checker. The repair-verification table
  had grown to 34 rows with distinct legal controls; it still carries hand
  written edits, not compiler-generated structured actions. The parser
  now stores each open call once in a `CallFrame` stack instead of three
  parallel stacks, while the remaining diagnostic-context state
  (`open_closers`, `constraints`, `enclosing_results`, `locals`) is
  still separate; the separate `enclosing_call_results` stack was folded
  into the call frame in #315.
- The review31 pass (#342 to #346) fixed five completion defects a
  follow-up review reported for `33315f8`: a call result that already
  matched its position no longer gets a bogus type claim, nested groups
  and calls close in source order (`Closer::GroupParen` records groups
  apart from argument lists), every call in a condition chain checks its
  own position and a condition-replacing move is terminal, an inner
  block restores the outer aliases a shadowing `let` removed, and an
  unannotated `let` keeps its non-unit value requirement. The review's
  performance finding was taken as well: the `main` signature diagnostic
  filters its binding-use rescans with one mention scan per block. The
  repair-verification table gained nine review31 rows (43 rows in total:
  the unannotated-`let` and trailing-comma `return` `print` completions,
  the alias that survives a shadowing inner block, the group-in-call
  closer order, the nested condition chain compare, the already-matching
  call result, the nested-operator operand step, the terminal condition
  move, and the matching-equality outer step), and the `REQ-072`
  conformance row now names that table's test and the new parser
  completion tests.
- The review32 pass (#349 to #352) fixed six completion and binding
  defects a follow-up review reported for `e38628f`: a trailing-comma
  `print` in a value position names its closer once, the terminal
  condition move keeps the original call in the checked repair, a nested
  mixed-type condition chain names the `Int` replacement and still compares
  the outer call, a group with a replaced inner value still names the
  enclosing call's parameter, a unit call in a value position names the
  move and the value, and a re-declaration of the tracked name no longer
  hides aliases created before it. The two test counters in
  `main_signature` are thread-local now. Five repair rows joined the
  table (48 rows in total), and all 48 rows were read against their help
  text: every edit matches what the help asks for. The review's
  follow-up completions (#354 to #358) extended the same value-position
  rule to the rest of the end-of-file path: a call cut off in a value
  position names the step the position needs (compare an `Int` in a `Bool`
  slot, replace a `Bool` in an `Int` slot, move a unit call), an enclosing
  operator whose result conflicts with the position names its replacement,
  an argument whose literal type differs from its parameter or carries a
  mismatched operator operand names that replacement, an over-full
  trailing comma names the extra argument to remove, and a replaced
  parenthesised group's closing `)` leaves the owed closer list; the
  trailing-comma path names the same operator replacement. Nineteen more
  repair rows joined the table (67 rows in total), each with a checked
  repair and a distinct legal control. The review's structured-repair
  proposal is recorded as
  [design 0003](../design/0003-structured-repair-actions.md), a draft that
  changes no M1 rule; the quadratic binding-use rescans for used bindings
  remain open because a shared walk cannot keep each binding's inferred
  scope and alias state, and the measured cost on the diagnostic path is
  recorded there.
- The review33 pass (#364 to #368) fixed nine completion and binding
  defects and two engineering items a follow-up review reported for
  `c2af9c8`: the parser's local-binding types moved to a hash index so a
  variable's type is one lookup instead of a backward scan, and
  operand-mismatch recording runs only while a call argument is open
  (review33 P2-01). The end-of-file completions were extended again: a
  trailing comma in a value position names the position step, a call cut
  off right after its opening `(` names the callee's remaining parameters
  or that it takes no arguments, an operand mismatch in an earlier
  argument survives a later argument, a chained unary operand checks each
  layer from the outermost in, a replaced operator expression inside a
  call argument still names the enclosing parameter, a unit call in a
  value position names the move and value when its argument is another
  call, and a `print` or unit call in a unit or `main` return names the
  move and `return;`; an alias keeps the tracked type through a later
  assignment. The conflicting-assignment repair row no longer changes the
  initializer value, and the CHANGELOG line #356 broke is restored. Eleven
  more repair rows joined the table (78 rows in total), each with a checked
  repair and a distinct legal control. The structured-repair proposal stays
  a draft (design 0003), and the quadratic binding-use rescans for used
  bindings remain open with the measurement recorded there. The argument
  completion helpers moved from `parser/arguments.rs` to
  `parser/argument_help.rs`, so the argument-list parser and its
  end-of-file completion text live in separate modules (review33 P3-02,
  #370).
- The review34 pass checked the end-of-file completion against a wider set of
  combinations and fixed one more class of contradictions: when an enclosing
  operator's result conflicts with the value position, the help names only the
  whole-expression replacement and drops the inner call, argument or
  comparison step that the replacement discards, a unit call inside such an
  operator names the outer position's type, and a value tail is checked
  against the declared return type. Three repair rows joined the table
  (81 rows in total) with three parser tests.
- A follow-up to that pass: a grouped value tail already names its inner
  replacement, so the prefix is no longer repeated (`fn f() -> Bool { (1`
  and `(print(1)` name the replacement once). One parser test covers the
  shapes.
- `compiler/tests/help_invariants.rs` guards the same invariants as a test:
  a matrix of declarations, statement heads and cut-off tails is compiled and
  every rejected help is checked for a repeated or contradictory edit,
  misplaced punctuation and unbalanced code spans. `navigation.md` names the
  file under test surfaces.
- A checker-side gap recorded in `docs/spec/diagnostics.md` is closed for
  one more shape: a non-equality operator whose operand fails names a
  wrong-type sibling operand too, so the help's edit leaves the operator
  accepted. One sema test covers the shapes.
- A comparison whose unit operand's inner operator failed now rewrites the
  statement alternative with both edits: the moved call supplies a value of
  the inner operand type and the unit sibling is called and replaced too.
  One sema test covers the shapes.
- `compiler/tests/help_invariants.rs` gains a checker-side matrix over
  operator and comparison positions and nested shapes, checked against the
  same invariants as the end-of-file matrices. The `REQ-072` conformance row
  names the parser, sema and invariant tests added for these shapes.
- `compiler/tests/help_invariants.rs` gains a fixed-seed random program
  generator (half the programs truncated) that checks the diagnostic field
  rules on every rejected program.
- The random program generator in `compiler/tests/help_invariants.rs` now
  also draws `else` branches, nested blocks, `loop`, extra declarations and
  parameters, and runs 20,000 programs.
- `compiler/tests/help_invariants.rs` gains a declaration-prefix matrix over
  function, parameter, return-type, body and statement prefixes cut off at
  end of file.
- A completion inside nested calls no longer repeats an inner step when an
  enclosing call frame is replaced as a whole, and the frames outside it
  still check their positions against the replacement value. Two repair rows
  joined the table (83 rows in total) with one parser test.
- A trailing comma on a unit call inside a condition now names the move and
  the condition replacement once, matching the non-trailing path; a nested
  `print` in that shape no longer repeats the condition step. A nested unit
  call in a value position names the move before the enclosing call and the
  value the position owes, an over-full unit call names the move and the
  value, a `print` inside a conflicting operator names the outer position's
  type, and a trailing-comma nested argument names its type fix before the
  move. Six repair rows joined the table (89 rows in total) with one parser
  test.
- A trailing comma after an operand whose comparison result mismatches the
  parameter names the argument replacement once (`pair(1 != true, ` did not
  repeat it); an expanded fixed-seed random scan over nested `u(`/`print(`
  calls found and this fixed it. One repair row joined the table (90 rows
  in total) with one parser test.
- An enclosing call frame past its declared arity names removing the extra
  argument, and an enclosing unit call feeding another call's argument
  names its move and the slot value; both came from an expanded 200,000
  random-program scan. Three repair rows joined the table (93 rows in
  total) with one parser test.
- An assignment to a parameter names a mutable local that shadows it at the
  start of the function body (`let mut a = a;`) rather than `let mut a = ...;`;
  the binding carries a parameter flag so the `let` and parameter edits stay
  distinct, and placing the shadow at the body start keeps a loop that
  assigns the parameter terminating where a per-iteration shadow would reset
  every pass. One repair row joined the table (94 rows in total).
- A whole-argument replacement names the declared parameter type rather
  than an operator operand type (`pair(true != 1,` names `Int`); a
  replaced comparison operand whose type differs from the parameter is
  fixed once for the slot. One repair row joined the table (95 rows in
  total) with one parser test.
- A recursive call whose result feeds an operator inside a discarded
  nested-block tail keeps the return type, while a bare call in a
  discarded tail still names removing it; one sema test covers the shapes.
- A `print` cut off before its `(` (`let x: Bool = print`) names the move
  to a statement and the value its position needs instead of writing `()`
  alone, which would still fail `E1111`; a standalone `print` keeps the
  empty-argument completion and `print(` in a value position shares the
  same context analysis through one `print_move_step` helper. One repair
  row joined the table (96 rows in total) with one parser test.
- A `let` that shadows a removed `main` parameter now hides it: a body
  that only uses the shadow needs no replacement binding and a shadowed
  parameter is not marked mutable by an assignment to the shadow, while
  the shadowing initializer still reads the parameter and a shadow in a
  nested block ends with that block. `collect_param_uses` replaces the
  name-only `collect_used_names` scan. One repair row joined the table
  (97 rows in total) with one sema test.
- Help composition reads structured facts instead of English phrases: the
  checker's `unit_function` and `sibling_operand` decisions (formerly
  `help.contains("returns no value")` and `help.contains("other
  operand")`/`"both operands"`) now come from internal `Diagnostic`
  flags set where each help branch is written, with `HelpClause` and
  `RewrittenHelp` carrying the sibling fact through enclosing steps. Output
  text and JSON are unchanged; one sema test covers the facts.
- `arguments()` in `parser/arguments.rs` shrank from 414 lines to about
  130: its trailing-comma end-of-file completion moved to
  `argument_help::eof_trailing_comma_help` (pure move, behavior
  unchanged).
- `print_where_value_in()`'s `Context::OperandCut` arm moved into
  `print_where_value_operand_cut()` in `sema/check/diagnostic.rs`; the match
  arms stay position branches and the operand-cut help is one named
  helper. Behavior and diagnostics are unchanged.
- `bad_binary_operands()`'s per-operator help match moved into
  `binary_operand_help()` in `sema/check/operator_diagnostic.rs` (pure
  move, behavior unchanged).
- `function_used_as_value()`'s `Context::OperandCut` arm moved into
  `function_value_operand_cut()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `unit_where_value_in()`'s `Context::OperandCut` arm moved into
  `unit_where_value_operand_cut()` in `sema/check/diagnostic.rs` (pure
  move, behavior unchanged).
- `wrong_argument_count()`'s `Context::OperandCut` arm moved into
  `wrong_argument_operand_cut()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `main_call_shape()`'s nested `visit`/`walk`/`param_type` helpers moved to
  module-level `visit_main_uses()`, `walk_main_uses()` and
  `main_param_type()` in `sema/check/main_signature.rs` (pure move,
  behavior unchanged).
- Clippy runs in the compiler CI job
  (`cargo clippy --locked --workspace --all-targets -- -D warnings`) on the
  pinned 1.97.0 toolchain, with the `clippy` component installed beside
  `rustfmt`. The 47 default lints that `-D warnings` reported were fixed
  (collapsed `if`s, redundant `format!`/`return`, iterator checks, the
  over-long parameter lists of `bad_binary_operands`, `name_use_in` and
  `emit_function` grouped into `BinaryOperands`, `UseLookup` and
  `ModuleContext`) with no behavior or diagnostic change.
- `scripts/measure_complexity.py` reports source size and function
  length from the checked-out tree, with the current numbers recorded in
  `docs/development/complexity.md` (observational, not a gate).
- `bare_return_in_value_function()` computes `block_completes()` once and
  reuses the result instead of rescanning the body for each branch
  (behavior unchanged).
- `block_inner()`'s value-tail and `return_type_name()`'s `->` end-of-file
  diagnostics moved to `value_tail_eof()` and `return_type_eof()` in
  `parser/eof.rs` (pure move, behavior unchanged).
- `expression_at()` and `arguments()`'s end-of-file diagnostics moved to
  `print_keyword_eof()`, `group_close_eof()`, `empty_argument_list_eof()`,
  `trailing_comma_eof()` and `argument_list_eof()` in `parser/eof.rs`
  (pure move, behavior unchanged).
- `parameter_list()`'s end-of-file diagnostics moved to
  `empty_parameter_list_eof()`, `parameter_name_eof()` and
  `parameter_colon_eof()` in `parser/eof.rs` (pure move, behavior
  unchanged).
- `function()`'s end-of-file diagnostics moved to `function_name_eof()`,
  `function_signature_open_eof()`, `main_return_type_eof()` and
  `main_body_open_eof()` in `parser/eof.rs` (pure move, behavior unchanged).
- `return_statement()`'s end-of-file diagnostics moved to
  `return_keyword_eof()` and `return_semicolon_eof()` in `parser/eof.rs`
  (pure move, behavior unchanged).
- `let_statement()`'s end-of-file diagnostics moved to `let_name_eof()`,
  `let_type_eof()` and `let_initializer_eof()` in `parser/eof.rs` (pure
  move, behavior unchanged).
- `block()` and `block_inner()`'s end-of-file diagnostics moved to
  `block_start_eof()` and `block_close_eof()` in `parser/eof.rs`, so the
  statement parser's token branches call named eof-help builders instead of
  constructing `E0201` inline (pure move, behavior unchanged).
- The syntactic scans share one `VisibleScope` type in
  `sema/check/scope.rs`: `syntactic_type()`, `assignment_target_type()`,
  the `main` shape walk, `name_use_in()` and `collect_param_uses()` resolve
  and shadow bindings through it instead of separate vectors (behavior
  unchanged).
- `wrong_argument_count()`'s non-equality arms moved into
  `wrong_argument_count_control_help()` and
  `wrong_argument_count_value_help()` behind `wrong_argument_count_help()`
  in `sema/check/name_diagnostic.rs` (pure move, behavior unchanged).
- `print_where_value_in()`'s value-requiring arms moved into
  `print_value_required_in()` and its operand arms into
  `print_operand_required_in()` in `sema/check/diagnostic.rs` (pure move,
  behavior unchanged).
- `eof_argument_list_help()`'s three declared-callee arms moved into
  `unit_callee_argument_list_help()`, `overfull_argument_list_help()` and
  `declared_argument_list_help()` in `parser/argument_help.rs` (pure move,
  behavior unchanged).
- `binary_operand_help()`'s four operator-category arms moved into
  `arithmetic_operand_help()`, `ordering_operand_help()`,
  `logical_operand_help()` and `equality_operand_help()` in
  `sema/check/operator_diagnostic.rs` (pure move, behavior unchanged).
- Expected-token messages in the parser pass an `Expected` value (phrase,
  named `NamedCloser`, alternative flag) instead of a bare `&str`, so
  `eof_help_for_accounted()` picks the owed closer from structure rather
  than searching the text for `" or "` and the closer's text; `Closer::text`
  is replaced by `Closer::named` (behavior unchanged).
- `eof_help_for_accounted()` in `parser/eof.rs` carries whether a help
  part is the trailing-closers clause as a tuple flag, so joining the parts
  no longer tests the text with `starts_with` (behavior unchanged).
- `binary_operand_help()` and `binary_operand_result_help()` in
  `sema/check/operator_diagnostic.rs` return whether their help carries the
  "or call the function as a separate statement instead" alternative, so
  `rewrite_statement_alternative()` no longer compares rewritten text with
  the original to detect a match (behavior unchanged).
- `eof_help_with_outer()` and the trailing-comma completion in
  `parser/argument_help.rs` take the "names the expression replacement"
  fact from `outer_unit_call_step()` and `unit_call_value_step()` as
  returned flags instead of searching the suffix or tail text for the
  phrase (behavior unchanged).
- `eof_grouped_value_tail()` and `eof_grouped_nested_tail()` in
  `parser/eof.rs` return whether their help already names the inner
  replacement, so their callers branch on that flag rather than searching
  the text (behavior unchanged).
- `function_used_as_value()`'s `Context::Tail` arm moved into
  `function_value_tail()` in `sema/check/name_diagnostic.rs` (pure move,
  behavior unchanged).
- `eof_trailing_comma_help()`'s move-steps block moved into
  `eof_trailing_comma_moves()` in `parser/argument_help.rs` (pure move,
  behavior unchanged).
- `Checker::infer()`'s `ExprKind::Binary` arm moved into
  `Checker::check_binary()` in `sema/check/checker.rs` (pure move, behavior
  unchanged).
- `wrong_argument_count()`'s three `Context::OperandSame` arms moved into
  `wrong_argument_operand_same()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `function_used_as_value()`'s `Context::Expected` arm moved into
  `function_value_expected()` in `sema/check/name_diagnostic.rs` (pure move,
  behavior unchanged).
- `enclosing_operand_step()`'s `Context::OperandCut` arm moved into
  `enclosing_operand_cut_step()` in `sema/check/operand_context.rs` (pure
  move, behavior unchanged).
- `bad_binary_operands()`'s result-mismatch block moved into
  `binary_operand_result_help()` in `sema/check/operator_diagnostic.rs` (pure
  move, behavior unchanged).
- `variable_called_as_function()`'s `Context::OperandCut` arm moved into
  `variable_called_operand_cut()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `eof_trailing_comma_help()`'s argument-fix block moved into
  `eof_trailing_comma_argument_steps()` in `parser/argument_help.rs` (pure
  move, behavior unchanged).
- `Checker::infer()`'s `ExprKind::Call` arm moved into
  `Checker::check_call()` in `sema/check/checker.rs` (pure move, behavior
  unchanged).
- `function_used_as_value()`'s `Context::OperandSame` arm moved into
  `function_value_operand_same()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `syntactic_type()` and `assignment_target_type()` share one
  `visible_local_type()` scan over the visible scope list in
  `sema/check/main_signature.rs`.
- `eof_argument_list_help()`'s unit-callee arm moved into
  `eof_unit_argument_list_help()` in `parser/argument_help.rs` (pure move,
  behavior unchanged).
- `name_use_in()`'s nested `Walk`/`Position`/`position_for`/`find_declaring`
  moved to module level in `sema/check/binding_use.rs`, leaving the entry
  point a 27-line setup and call (pure move, behavior unchanged).
- The end-of-file completion for a `print` keyword cut off before its `(`
  now records its missing `()` plus the owed closers as an append action
  through `print_keyword_plain_help()` and `Expected::opening()` (a literal
  lead an append begins with). `append_completes_statement()` additionally
  requires `program_declares_legal_main()` (exactly one top-level `main`
  in the pre-scan, with no parameters and no return type), and accepts a
  statement-position completion with no call frame. The `fn main` and
  `fn main(` header appends apply the same rule from the other side: they
  are recorded only when the pre-scan has seen no `main` declaration yet,
  because a second one would fail E1003.
- The generic expected-token completion in `eof_completion()` gates its
  append on the same `program_declares_legal_main()` the call completions
  use, so `fn other() { let v: Int = 1` stays prose-only while the program
  has no legal `main` (and records `; }` once one is declared).
  `program_declares_legal_main()` now also requires the pre-scan's
  `declarations_ok`: a repeated function name or a `print` declaration
  (E1003), a repeated parameter name (E1004) or a parameter list past the
  limit (E0205) fails the checker's declaration phase, so every append stays
  prose-only then too.
- The end-of-file completion for `print(` in a statement position now
  records its closing `)` and owed closers as an append action through
  `print_empty_list_help()` in `parser/argument_help.rs` (`print()` is a
  legal statement per REQ-060); a value position, a condition, an enclosing
  call and a value-returning body stay prose-only.
- The append action's contract now covers a file that ends inside a `//`
  comment: `RepairAction::apply()` in `diag.rs` puts the appended text on a
  new line when a scan that skips string literals finds the file ends in a
  line comment, and the parser tests apply their recorded action through it.
- The move-to-statement completion step carries a `moves_call` flag in
  `parser/argument_help.rs`'s `StepClause`, so the four places that tested
  the rendered step text against `MOVE_CALL_STEP` read the flag instead
  (`eof_help_with_outer_repair()` and `eof_trailing_comma_help()`); rendered
  help is unchanged.
- The end-of-file completion for a zero-parameter call cut off right after
  `(` now records its closing `)` and the owed closers as an append action
  through `eof_help_with_outer_repair()` and
  `eof_help_for_accounted_repair()`; a call that still owes a parameter or a
  position step stays prose-only (rendered help unchanged). The action is
  further gated on `append_completes_statement()`: the call must be the
  statement-like expression itself with its result fitting the position around
  it, so a unit call in a `let`, an operand, another call's argument or a
  condition records no action.
- `eof_help_with_outer_repair()`'s position-step selection and its two
  `format!` sentence builds moved into `enclosing_local_step()` and a
  sentence/paren-count choice in `parser/argument_help.rs` (pure move,
  rendered help unchanged).
- `parser/eof.rs`'s three copies of the lowercase-first-letter prefix join
  moved into `prefixed_sentence()` (pure move, rendered help unchanged).
- `CHANGELOG.md`'s `[Unreleased]` section was consolidated: one `Added`,
  one `Fixed` and one `Changed` heading, with the complexity-baseline entry
  and the `memcpy` declaration-order fix folded into the first sections (no
  entry added or removed).
- `codegen.rs` declares `memcpy` after the string-literal and trap-message
  data items again, restoring the declaration order the `generate()` split
  in #488 had changed (object bytes keep the original symbol order).
- The [complexity baseline](complexity.md) was refreshed to `a645a1d`: 3
  functions at or over 100 lines, all `#[test]` functions in `link.rs`; no
  production function remains at or over the threshold.
- `check_linked()`'s stages moved into `open_linked_output()`,
  `check_elf_header()`, `check_program_header()`, `check_loadable_segment()`
  and `check_interpreter_segment()` behind `ElfLayout` / `SegmentSeen` in
  `link.rs` (pure move, behavior unchanged).
- `emit_function()`'s reference declarations moved into
  `declare_function_refs()` behind `FunctionRefs` in `codegen.rs` (pure
  move, emitted bytes unchanged).
- `emit_write_all()`'s loop IR moved into `emit_write_all_ir()` and
  `emit_write_all_poll()` behind `WriteAllBlocks` in `codegen.rs` (pure move,
  emitted bytes unchanged).
- `link()`'s stages moved into `write_object_file()`, `run_linker()`,
  `verify_partial_output()`, `set_output_executable()` and `commit_output()`
  in `link.rs` (pure move, behavior unchanged).
- `generate()`'s module setup moved into `declare_functions()`,
  `declare_imports()`, `define_literals()`, `define_messages()`,
  `declare_write_all()` and `define_main_wrapper()` in `codegen.rs` (pure
  move, behavior unchanged).
- `build()` in `driver.rs` delegates `--help` output to `build_help()` and
  the option forms to `build_option()` (pure move, behavior unchanged).
- `eof_completion()`'s owed-closer and tail-brace computation moved into
  `completion_owed()` in `parser/eof.rs` (pure move, behavior unchanged).
- `primary()`'s `Print`, `Ident` and `LParen` arms moved into
  `primary_print()`, `primary_ident()` and `primary_group()` in
  `parser/expressions.rs` (pure move, behavior unchanged).
- `scan_function_signatures()` in `parser/mod.rs` delegates one declaration
  to `scan_signature()`, `scan_parameters()`, `scan_return_type()` and
  `skip_block_body()` (pure move, behavior unchanged).
- `eof_group_end_help_for_position()`'s condition, `return`, replacement and
  inner-literal branches moved into `eof_group_end_in_condition()`,
  `eof_group_end_in_return()`, `eof_group_end_replacement()` and
  `group_replacement_help()` in `parser/eof.rs` (pure move, behavior
  unchanged).
- `eof_grouped_value_tail()`'s enclosing-result and inner-type branches moved
  into `eof_grouped_overall_tail()` and `eof_grouped_inner_tail()` in
  `parser/eof.rs` (pure move, behavior unchanged).
- `bad_main_signature()`'s help clauses moved into `main_binding_help()`,
  `main_return_help()` and `main_call_help()` in
  `sema/check/main_signature.rs` (pure move, behavior unchanged).
- `visit_main_uses()` in `sema/check/main_signature.rs` delegates its
  recursion to a `MainUseWalk` (`visit()`, `call_uses()`, `print_uses()`,
  `unary_uses()`, `binary_uses()`) (pure move, behavior unchanged).
- `Walk::statement()`'s `Let` and `Assign` arms moved into
  `let_statement()` and `assign_statement()` in `sema/check/binding_use.rs`
  (pure move, behavior unchanged).
- `infer()`'s `Var`, `Print`, `Unary` and `Paren` arms moved into
  `infer_variable()`, `infer_print()`, `infer_unary()` and
  `infer_parenthesised()` in `sema/check/checker.rs` (pure move, behavior
  unchanged).
- `statement()`'s `Let`, `Assign`, `If`, `While` and `Return` arms moved
  into `let_statement()`, `assign_statement()`, `if_statement()`,
  `while_statement()` and `return_statement()` in `sema/check/checker.rs`
  (pure move, behavior unchanged).
- `expected_let_init()`'s binding-use mismatch branch moved into
  `let_init_use_mismatch()`, `let_init_value_use()` and
  `let_init_mismatch_help()` in `sema/check/checker.rs` (pure move,
  behavior unchanged).
- `arguments()` in `parser/arguments.rs` delegates its per-argument slot
  setup to `parse_argument()` and its separator handling to
  `argument_separator()` (pure move, behavior unchanged).
- `print_value_required_in()`'s typed value positions moved into
  `print_typed_value_required()` in `sema/check/diagnostic.rs` (pure move,
  behavior unchanged).
- `print_where_value_operand_cut()` and `unit_where_value_operand_cut()`'s
  cut branches moved into `print_operand_cut_help()` and
  `unit_operand_cut_help()` behind `PrintOperandCut` / `UnitOperandCut` in
  `sema/check/diagnostic.rs` (pure move, behavior unchanged).
- `string_outside_print()`'s per-position help moved into
  `string_outside_print_help()` and `string_outside_print_operand_cut()` in
  `sema/check/diagnostic.rs` (pure move, behavior unchanged).
- The [complexity baseline](complexity.md) was refreshed to `c98b7ec`: 25
  functions at or over 100 lines (down from 41 at `f036f11`), with none left
  in `sema/check/name_diagnostic.rs`, `operator_diagnostic.rs` or
  `operand_context.rs`.
- `statement_alternative()` and `value_alternative()` in
  `sema/check/operator_diagnostic.rs` build the moved-call clause from a
  plural flag passed by `rewrite_statement_alternative()` (read from the
  `Alternative` variant), so no `.replace()` on the rendered sentence
  remains (rendered help unchanged).
- `unknown_callee()`'s `Return`, `Tail`, `Expected`, `Condition`, `Operand`,
  `OperandSame`, `OperandCut` and unit-position arms moved into
  `unknown_callee_return()`, `unknown_callee_tail()`,
  `unknown_callee_expected()`, `unknown_callee_condition()`,
  `unknown_callee_operand()`, `unknown_callee_operand_same()`,
  `unknown_callee_operand_cut()` and `unknown_callee_unit_position()` in
  `sema/check/name_diagnostic.rs` (pure move, behavior unchanged).
- `binary_operand_help()` and `result_operand_help()` carry the
  statement-alternative clause as an `Alternative` enum on `OperandHelp` in
  `sema/check/operator_diagnostic.rs`, and `rewrite_statement_alternative()`
  renders the clause or the position's replacement from it instead of
  replacing the clause text inside the sentence (rendered help unchanged).
- `variable_called_as_function()`'s `Condition`, `Return`, `Expected`,
  `Operand`, `OperandSame` and `Tail` arms moved into
  `variable_called_condition()`, `variable_called_return()`,
  `variable_called_expected()`, `variable_called_operand()`,
  `variable_called_operand_same()` and `variable_called_tail()` in
  `sema/check/name_diagnostic.rs` (pure move, behavior unchanged).
- `binary_operand_help()` and `result_operand_help()` in
  `sema/check/operator_diagnostic.rs` return an `OperandHelp` struct with an
  `ends_instead` flag, so `bad_binary_operands()` appends the outer step from
  the flag instead of stripping `" instead"` from the rendered sentence;
  `RewrittenHelp::into_sentence()` renders the `instead` word once (rendered
  help unchanged).
- `unit_call_value_step()` in `parser/argument_help.rs` returns a
  `UnitCallStep` struct, with `unit_call_step()` and
  `unit_call_return_step()` sharing the return-value fallback, so
  `eof_unit_argument_list_help()` and `overfull_argument_list_help()` take
  the closing clause and remainder from the struct instead of editing or
  splitting the sentence (rendered help unchanged).
- `wrong_argument_operand_cut()`'s branches moved into
  `wrong_argument_wanted_help()`, `wrong_argument_unit_peer_help()`,
  `wrong_argument_typed_peer_help()` and `wrong_argument_no_peer_help()` in
  `sema/check/name_diagnostic.rs` (pure move, behavior unchanged).
- `function_value_operand_cut()`'s branches moved into
  `function_value_wanted_match()`, `function_value_unit_cut()`,
  `function_value_wanted_other()` and `function_value_same_operand_cut()` in
  `sema/check/name_diagnostic.rs` (pure move, behavior unchanged).
- `function_used_as_value()`'s `Condition`, `Return`, `Operand`, `Value` and
  `Init` arms moved into `function_value_condition()`, `function_value_return()`,
  `function_value_operand()`, `function_value_value()` and
  `function_value_init()` in `sema/check/name_diagnostic.rs` (pure move,
  behavior unchanged).
- `enclosing_operand_cut_step()`'s branches moved into `cut_wanted_step()`,
  `cut_same_type_step()`, `cut_sibling_step()` and `cut_repaired()` in
  `sema/check/operand_context.rs` (pure move, behavior unchanged).
- `bad_unary_operand()`'s help moved into `unary_operand_help()`, with
  `unary_cut_step()` and `unary_cut_help()` for the cut branch, in
  `sema/check/operator_diagnostic.rs` (behavior unchanged).
- `Diagnostic` gains `append_help()`, `append_then_help()` and `push_help()`
  in `diag.rs`, replacing the checker's manual `trim_end_matches('.')` +
  `format!` help rewrites (rendered help unchanged).
- `undefined_variable()`'s `Context::OperandCut` branch moved into
  `undefined_variable_operand_cut()` in `sema/check/name_diagnostic.rs` (pure
  move, behavior unchanged).
- `binary_operand_result_help()`'s branches moved into
  `operand_cut_result_help()` and `result_operand_help()`, with
  `operand_fix_phrase()` shared, in `sema/check/operator_diagnostic.rs` (pure
  move, behavior unchanged).
- `eof_trailing_comma_help()` splits into `trailing_comma_suffix()` and
  `trailing_comma_chain()`, and both it and `eof_help_with_outer()` share
  `innermost_call_step()` in `parser/argument_help.rs` (behavior unchanged).
- `enclosing_argument_tail()` and `enclosing_group_tail()` share one
  `enclosing_chain_tail()` walk (with `frame_closers()` and `frame_step()`)
  in `parser/argument_help.rs` (behavior unchanged).
- `eof_value_tail_help()`'s per-position branches moved into
  `value_tail_nested_help()`, `value_tail_main_help()`,
  `value_tail_return_help()` and `value_tail_unit_help()` in
  `parser/eof.rs` (pure move, behavior unchanged).
- `join_step()` no longer inspects the base for a trailing `, then`;
  `continue_step()` joins a clause with its `, then` step from structure and
  the operator builders stop passing dangling connectives (behavior
  unchanged).
- `rewrite_statement_alternative()`'s per-context replacement table moved
  into `statement_alternative()` and `value_alternative()` in
  `sema/check/operator_diagnostic.rs` (pure move, behavior unchanged).
- `walk_main_uses()`'s body moved into a `MainWalk` walker (`run()`,
  `statement()`, `nested()`, `inferred_let_type()`, `tail()`) in
  `sema/check/main_signature.rs` (pure move, behavior unchanged).
- `outer_need_step()` returns a `NeedStep` whose clause omits the `and `
  connective; the operand, operator, name and diagnostic builders join it
  through `clause()` / `and_clause()` instead of stripping the rendered
  prefix from the sentence (behavior unchanged).
- `eof_completion()`'s trailing-closers clause building and append-action
  recording moved into `eof_closing_parts()` behind an `AppendRepair`
  accumulator, keeping the completion entry point at 100 lines (behavior
  unchanged).
- `parameter_list()` and `let_statement()`'s remaining end-of-file `E0201`
  diagnostics moved to `parameter_limit_at_eof()`, `main_parameter_at_eof()`,
  `let_equals_eof()` and `let_equals_expected_at()` in `parser/eof.rs` (pure
  move, behavior unchanged).
- `flow.rs`'s separate body scans (`block_completes`, `block_has_value_return`,
  `block_has_bare_return`, `body_calls_own_name`, `count_value_returns`) are
  now one `body_summary()` walk returning `BodySummary` (completion, tail,
  value returns, bare return, self-call). `Checker` caches it in a `OnceCell`
  and the `return`/tail/`main` diagnostic builders take it as a value, so a
  single diagnostic walks the body once instead of up to four times.
- Structured repair actions (design 0003, still a draft) started with an
  internal slice: `Diagnostic` can carry a crate-internal
  `RepairAction::Append`, and the parser's generic end-of-file completion
  (`eof_help_with_repair()` / `eof_completion()` in `parser/eof.rs`) records
  the closers it names as one append action derived from the same owed-closer
  and tail computation as the sentence. Actions are not rendered in text or
  JSON and no public interface changes; one parser test applies the action
  and rechecks the result; `main` headers cut off at end of file (`fn main`,
  `fn main(`) also record the append that completes the declaration.

## What this review does not claim

- It does not claim M1 is feature-complete relative to M2 or the design
  documents; those remain proposals in the [delivery plan](roadmap.md) and
  [design index](../design/README.md).
- It does not re-decide any rule; a conflict between this page and the
  specification is a documentation defect, and the specification wins.
- It does not make a performance claim; the measurements are observations on
  one runner class.
