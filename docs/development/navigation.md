# Compiler source navigation

Where to look before changing something, and what to run afterwards. The
[development guide](README.md) explains the stage order; this page is the
index from a task to the files and tests that own it.

## Module map

| Module | Path | Responsibility | Inputs → output | Key constraints |
| --- | --- | --- | --- | --- |
| CLI and driver | [main.rs](../../compiler/src/main.rs), [driver.rs](../../compiler/src/driver.rs), [edition.rs](../../compiler/src/edition.rs) | Argument handling, language profile selection, phase order, file IO | argv + files → process exit and files | Usage errors precede reading; source checking precedes backend selection; failed builds leave the old output untouched; `--edition=m1|m2` selects one profile per invocation (M1 default) |
| Diagnostics | [diag.rs](../../compiler/src/diag.rs) | The single `Diagnostic` type, its `HelpJoin`/`join_help` clause joins, `RepairAction` list and text/JSON renderers | diagnostic → text lines, compact JSON or internal repairs | REQ-073, REQ-074 and REQ-090; both renderings share one value; append clauses through `append_help`/`append_then_help` (`push_help`/`push_then_help`), never by trimming `help` locally; a nonempty appended clause drops incomplete `repairs` |
| Lexer | [lexer.rs](../../compiler/src/lexer.rs) | Source text → token list ending in `Eof`, each token carrying its location and byte span; `lex_with_trivia()` also returns the whitespace runs and line comments between tokens | `&str` → `Token` list, or `Lexed` with trivia | REQ-001 to REQ-006: literal limits, line endings, columns, nesting of comments; tokens and trivia partition the source bytes |
| Source identity | [source.rs](../../compiler/src/source.rs) | UTF-8 byte spans and the line-start index | `&str` + byte offset → `Span`, `Location` | REQ-001, REQ-002: CRLF is one line break, a tab and a multibyte character are one column each |
| Parser | [parser/mod.rs](../../compiler/src/parser/mod.rs), [declarations.rs](../../compiler/src/parser/declarations.rs), [prescan.rs](../../compiler/src/parser/prescan.rs), [parser/expressions.rs](../../compiler/src/parser/expressions.rs), [parser/statements.rs](../../compiler/src/parser/statements.rs), [parser/arguments.rs](../../compiler/src/parser/arguments.rs), [parser/argument_help.rs](../../compiler/src/parser/argument_help.rs), [argument_help/comma.rs](../../compiler/src/parser/argument_help/comma.rs), [argument_help/frames.rs](../../compiler/src/parser/argument_help/frames.rs), [argument_help/arguments.rs](../../compiler/src/parser/argument_help/arguments.rs), [parser/eof.rs](../../compiler/src/parser/eof.rs), [eof/completion.rs](../../compiler/src/parser/eof/completion.rs), [eof/context.rs](../../compiler/src/parser/eof/context.rs), [eof/group.rs](../../compiler/src/parser/eof/group.rs), [eof/value_tail.rs](../../compiler/src/parser/eof/value_tail.rs) | Tokens → `ast::Program`, statements and blocks, and end-of-file completions | token list → AST or `E0201` | Grammar of `docs/spec/grammar.md`; the parser sees syntax, not types; completion help is syntax-determined |
| AST | [ast.rs](../../compiler/src/ast.rs) | Syntax tree with locations and byte spans | — | Locations are preserved for traps and diagnostics; each `Expr` also carries the `Span` of its tokens for repair actions |
| Semantic checker | [sema/mod.rs](../../compiler/src/sema/mod.rs), [sema/check.rs](../../compiler/src/sema/check.rs), [sema/check/main_signature.rs](../../compiler/src/sema/check/main_signature.rs), [sema/check/diagnostic.rs](../../compiler/src/sema/check/diagnostic.rs), [diagnostic/unit.rs](../../compiler/src/sema/check/diagnostic/unit.rs), [diagnostic/print.rs](../../compiler/src/sema/check/diagnostic/print.rs), [diagnostic/branch.rs](../../compiler/src/sema/check/diagnostic/branch.rs), [sema/check/binding_use.rs](../../compiler/src/sema/check/binding_use.rs), [sema/check/scope.rs](../../compiler/src/sema/check/scope.rs), [sema/check/operand_context.rs](../../compiler/src/sema/check/operand_context.rs), [sema/check/operator_diagnostic.rs](../../compiler/src/sema/check/operator_diagnostic.rs), [sema/check/name_diagnostic.rs](../../compiler/src/sema/check/name_diagnostic.rs), [name_diagnostic/callable.rs](../../compiler/src/sema/check/name_diagnostic/callable.rs), [name_diagnostic/arguments.rs](../../compiler/src/sema/check/name_diagnostic/arguments.rs), [name_diagnostic/value.rs](../../compiler/src/sema/check/name_diagnostic/value.rs), [sema/check/flow.rs](../../compiler/src/sema/check/flow.rs), [sema/check/declaration_diagnostic.rs](../../compiler/src/sema/check/declaration_diagnostic.rs), [sema/check/checker.rs](../../compiler/src/sema/check/checker.rs) | Declarations, scopes, types, control flow, lowering, and the `main` signature diagnostic | `ast::Program` → `hir::Program` or a diagnostic | Stops at the first error; phase order in `docs/spec/diagnostics.md`; the only place that knows types |
| Semantic tests | [sema/tests.rs](../../compiler/src/sema/tests.rs) | Unit tests for the checker and its help text | — | Every repaired message is checked against a program that type-checks |
| HIR | [hir.rs](../../compiler/src/hir.rs) | Typed intermediate form, type table, per-use binding ids and trap locations | — | Slot ids for codegen; binding use list carries `BindingId` and kind independent of slots |
| Code generation | [codegen.rs](../../compiler/src/codegen.rs), [stmts.rs](../../compiler/src/codegen/stmts.rs), [values.rs](../../compiler/src/codegen/values.rs), [branch.rs](../../compiler/src/codegen/branch.rs) | HIR → Cranelift IR → object file (`codegen.rs` module/runtime scaffolding; `stmts.rs` statement/control-flow lowering; `values.rs` aggregate values; `branch.rs` expressions, operators, branches and `match`) | `hir::Program` → object bytes | Linux x86-64 only; evaluation order, short circuiting, checked arithmetic |
| Linking | [link.rs](../../compiler/src/link.rs), [verify.rs](../../compiler/src/link/verify.rs) | Scratch directory and atomic replace (`link.rs`); ELF executable/interpreter validation (`link/verify.rs`) | object + scratch → executable | Never replace on failure; restore owner access before removal; remove temp files |
| Repository checks | [scripts/check_repo.py](../../scripts/check_repo.py) | Documentation, guide-table, evidence-scanner and workflow embedded-script checks | repository text → exit status | Reads source patterns and compiles embedded Python; does not execute it; see `docs/guide.md` and `docs/development/m1-review.md` |
| Measurement | [scripts/measure_reef_build.py](../../scripts/measure_reef_build.py), [scripts/measure_complexity.py](../../scripts/measure_complexity.py) | AOT build timing and disk measurement; source size and function-length baseline | compiler + workloads → JSON/Markdown records; sources → size report | Observational only; see `docs/development/builds.md` and `docs/development/complexity.md` |

## Change this → read these

| Task | Read | Tests that must stay green |
| --- | --- | --- |
| Add or change a grammar rule | `docs/spec/grammar.md`, `compiler/src/parser/mod.rs` (driver and token cursor) and `compiler/src/parser/declarations.rs` (functions, parameters, record/variant declarations and type names); `compiler/src/parser/expressions.rs` (expressions, operators, calls and groups); `compiler/src/parser/statements.rs` (blocks and statements); `compiler/src/parser/arguments.rs` (call argument lists) and `compiler/src/parser/argument_help.rs` (their completion helpers) | `cargo test --test diagnostics`, `compiler/src/parser/tests.rs`, `compiler/tests/e2e.rs` |
| Change a diagnostic code, message or help | `docs/spec/diagnostics.md`, `compiler/src/diag.rs` (`HelpJoin` and `Diagnostic` repair invalidation rules), `compiler/src/sema/check.rs` (the builder that fires; `sema/check/main_signature.rs` holds the `E1006` `main` signature help, `sema/check/binding_use.rs` the binding-use analysis, `sema/check/diagnostic.rs` the diagnostic constructor entry points and articles (`sema/check/diagnostic/unit.rs` unit-value errors, `sema/check/diagnostic/print.rs` `print` and string value-position errors, `sema/check/diagnostic/branch.rs` condition, discard, branch, assignment and control-flow errors) and `sema/check/operand_context.rs` the operand and position contexts, `sema/check/operator_diagnostic.rs` the operator operand diagnostic entry points with unary wording in `sema/check/operator_diagnostic/unary.rs`, operand edit and statement-alternative clauses in `sema/check/operator_diagnostic/operand.rs`, binary result-position builders in `sema/check/operator_diagnostic/binary.rs`, record and variant operand builders in `sema/check/operator_diagnostic/record.rs` and tail/`return` mismatch builders in `sema/check/operator_diagnostic/position.rs` and `sema/check/name_diagnostic.rs` the undefined-name and assignment-target diagnostics plus entry points (`sema/check/name_diagnostic/value.rs` function-as-value and assignment-target wording, `sema/check/name_diagnostic/callable.rs` variable-called and unknown-callee diagnostics, `sema/check/name_diagnostic/arguments.rs` argument-count and argument-position diagnostics), `sema/check/flow.rs` the syntactic flow and tree-scan helpers and `sema/check/declaration_diagnostic.rs` the declaration diagnostics and `sema/check/checker.rs` the per-function checker core (scopes, `infer_with_use`, expected-type checks; statements and condition checks live in `sema/check/checker/stmts.rs`, expression inference in `sema/check/checker/exprs.rs`)), `sema/tests.rs` | `compiler/tests/diagnostics.rs` goldens (text and JSON), `every_registered_code_is_exercised` |
| Change end-of-file completion | `compiler/src/parser/eof.rs` and `compiler/src/parser/eof/{completion,context,group,value_tail}.rs` (`eof_*` helpers), `compiler/src/parser/mod.rs` (`Closer`) and `compiler/src/parser/prescan.rs` (signature pre-scan), `docs/spec/diagnostics.md` | `parser/tests.rs` (`end_of_file_*`), `compiler/tests/diagnostics.rs` EOF cases |
| Change a type rule or operator | `docs/spec/semantics.md`, `docs/spec/arithmetic.md`, `compiler/src/sema/check.rs` (`check_binary_operand_types`), `compiler/src/sema/check/operand_context.rs` (`operand_context`, `comparison_operand_context`) | `sema/tests.rs`, `compiler/tests/e2e.rs` (REQ-050…REQ-059), `diagnostics.rs` |
| Change evaluation order or traps | `docs/spec/semantics.md` REQ-015…016, `docs/spec/arithmetic.md`, `compiler/src/codegen.rs` and `compiler/src/codegen/{stmts,values,branch}.rs` | `compiler/tests/e2e.rs` (`req_015_*`, `req_016_*`, `req_050_*`…`req_058_*`) |
| Change output bytes or `print` | `docs/spec/io.md` REQ-060…064, `compiler/src/codegen.rs` | `e2e.rs` (`req_060_*`…`req_064_*`), `cli.rs` |
| Change the link step or cleanup | `docs/spec/cli.md` REQ-081, REQ-087, `compiler/src/link.rs` | `link.rs` unit tests, `compiler/tests/cli.rs` linker tests |
| Change the measurement workflow | `docs/development/builds.md`, `.github/workflows/ci.yml`, `scripts/measure_reef_build.py` | `repo-checks`, the CI measurement step and its confirmation |
| Change the guide task table | `docs/guide.md`, `scripts/check_repo.py` (`asserted_outputs`) | `repo-checks` and `compiler/tests/diagnostics.rs` scanner tests |
| Change the M1 specification | `docs/spec/README.md` and the affected chapter; an RFC is required for new rules | `the_conformance_table_*`, `repo-checks` |

## Test surfaces

- `compiler/src/<module>/tests.rs` — unit tests that can see module internals.
  Sema tests live in `sema/tests.rs`; parser tests in `parser/tests.rs`.
- `compiler/tests/diagnostics.rs` — diagnostic corpus (text and JSON),
  traceability of `docs/spec/conformance.md` and the two evidence scanners
  mirrored from `scripts/check_repo.py`.
- `compiler/tests/cli.rs` — exit status, streams, permission and cleanup cases.
- `compiler/tests/e2e.rs` — builds and runs fixtures; the single source for
  trap positions, output bytes and evaluation order.
- `compiler/tests/help_invariants.rs` — combinatorial invariants over
  end-of-file completion help: no repeated, contradictory or malformed edit
  across operator, call, group and tail shapes.
- `scripts/check_repo.py` — repository conventions, the guide task table,
  YAML syntax, workflow pinning and the guide's deterministic evidence scan.

Builds and tests run only in GitHub Actions; the latest PR head's
`repo-checks` and `compiler` jobs are the authority. See
[development guide](README.md) and [build guide](builds.md).

## Where the history lives

Review-round notes belong in the changelog and in the review records, not in
inline comments. Keep comments that explain a non-obvious rule or a boundary
(why a decision is made, which requirement it satisfies), and drop comments
that only record which review found the issue when the changelog entry
already says so.
