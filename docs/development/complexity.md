# Source complexity baseline

This page records a reproducible baseline for the size and shape of the
Reef compiler sources, alongside the [AOT build
measurements](builds.md). Both are observations: `measure_complexity.py`
reports what the checked-out sources contain and never fails on a
threshold.

## Running the measurement

From a checkout of the revision being compared:

```text
python3 scripts/measure_complexity.py
python3 scripts/measure_complexity.py --json
```

The script lives in [`scripts/measure_complexity.py`](../../scripts/measure_complexity.py).
It reads `compiler/src/**/*.rs`, skips `tests.rs` files and directories
named `tests`, and prints totals, per-file lines and the list of functions
at or over `FUNCTION_LINE_THRESHOLD` (100 lines). A function's length runs
from its `fn` signature line to its closing brace; braces inside string
literals, char literals and line comments are ignored, so a nested block
still counts once for its own function.

The count is a scan of the source text, not a Rust syntax tree: a function
written inside a macro body is not reported, and a `fn`-shaped token in a
raw string would be. The repository uses neither today, so the numbers
below describe the current tree exactly.

## Baseline

Recorded at commit `f036f11` (`main`), 2026-12-28, with the script above:

| Metric | Value |
| --- | ---: |
| Files | 27 |
| Lines | 20,015 |
| Functions | 515 |
| Functions at or over 100 lines | 41 |

### Files by size

| File | Lines | Functions | Longest function | Long functions |
| --- | ---: | ---: | ---: | ---: |
| `link.rs` | 2,486 | 66 | 207 | 5 |
| `codegen.rs` | 2,338 | 86 | 181 | 3 |
| `parser/argument_help.rs` | 1,754 | 33 | 151 | 4 |
| `sema/check/name_diagnostic.rs` | 1,617 | 20 | 171 | 6 |
| `parser/eof.rs` | 1,612 | 50 | 152 | 4 |
| `sema/check/diagnostic.rs` | 1,089 | 25 | 125 | 4 |
| `sema/check/operator_diagnostic.rs` | 1,072 | 15 | 177 | 3 |
| `parser/mod.rs` | 1,044 | 37 | 102 | 1 |
| `sema/check/checker.rs` | 1,001 | 23 | 138 | 3 |
| `lexer.rs` | 808 | 26 | 83 | 0 |
| `sema/check/main_signature.rs` | 768 | 14 | 190 | 3 |
| `sema/check/operand_context.rs` | 583 | 13 | 143 | 1 |
| `driver.rs` | 514 | 19 | 101 | 1 |
| `parser/statements.rs` | 456 | 14 | 80 | 0 |
| `sema/check.rs` | 455 | 9 | 76 | 0 |
| `sema/check/binding_use.rs` | 437 | 10 | 109 | 1 |
| `parser/expressions.rs` | 419 | 9 | 129 | 1 |
| `diag.rs` | 369 | 14 | 28 | 0 |
| `sema/check/flow.rs` | 333 | 10 | 72 | 0 |
| `ast.rs` | 280 | 2 | 17 | 0 |
| `hir.rs` | 235 | 5 | 17 | 0 |
| `parser/arguments.rs` | 133 | 1 | 118 | 1 |
| `sema/check/declaration_diagnostic.rs` | 66 | 5 | 13 | 0 |
| `sema/check/scope.rs` | 64 | 6 | 7 | 0 |
| `main.rs` | 42 | 3 | 13 | 0 |
| `lib.rs` | 27 | 0 | 0 | 0 |
| `sema/mod.rs` | 13 | 0 | 0 | 0 |

### Functions at or over 100 lines

The 41 functions, longest first:

| File | Function | Line | Lines |
| --- | --- | ---: | ---: |
| `link.rs` | `link` | 406 | 207 |
| `link.rs` | `check_linked` | 809 | 192 |
| `sema/check/main_signature.rs` | `walk_main_uses` | 220 | 190 |
| `codegen.rs` | `generate` | 89 | 181 |
| `link.rs` | `check_linked_rejects_a_truncated_or_invalid_elf_header` | 1339 | 181 |
| `sema/check/operator_diagnostic.rs` | `binary_operand_result_help` | 639 | 177 |
| `sema/check/name_diagnostic.rs` | `function_used_as_value` | 345 | 171 |
| `sema/check/name_diagnostic.rs` | `function_value_operand_cut` | 522 | 167 |
| `sema/check/name_diagnostic.rs` | `wrong_argument_operand_cut` | 1149 | 163 |
| `sema/check/operator_diagnostic.rs` | `rewrite_statement_alternative` | 192 | 154 |
| `parser/eof.rs` | `eof_value_tail_help` | 1460 | 152 |
| `parser/argument_help.rs` | `enclosing_argument_tail` | 132 | 151 |
| `parser/argument_help.rs` | `enclosing_group_tail` | 454 | 151 |
| `parser/eof.rs` | `eof_help_for_accounted` | 53 | 151 |
| `parser/argument_help.rs` | `eof_trailing_comma_help` | 1608 | 146 |
| `sema/check/name_diagnostic.rs` | `variable_called_as_function` | 841 | 143 |
| `sema/check/operand_context.rs` | `enclosing_operand_cut_step` | 132 | 143 |
| `sema/check/checker.rs` | `expected_let_init` | 347 | 138 |
| `sema/check/operator_diagnostic.rs` | `bad_unary_operand` | 20 | 136 |
| `parser/eof.rs` | `eof_grouped_value_tail` | 474 | 131 |
| `parser/expressions.rs` | `primary` | 290 | 129 |
| `sema/check/name_diagnostic.rs` | `unknown_callee` | 1015 | 128 |
| `parser/eof.rs` | `eof_group_end_help_for_position` | 703 | 127 |
| `sema/check/checker.rs` | `statement` | 39 | 125 |
| `sema/check/diagnostic.rs` | `string_outside_print` | 835 | 125 |
| `sema/check/diagnostic.rs` | `print_where_value_operand_cut` | 552 | 121 |
| `codegen.rs` | `emit_write_all` | 851 | 120 |
| `sema/check/diagnostic.rs` | `unit_where_value_operand_cut` | 202 | 120 |
| `parser/arguments.rs` | `arguments` | 15 | 118 |
| `sema/check/main_signature.rs` | `visit_main_uses` | 100 | 114 |
| `sema/check/name_diagnostic.rs` | `undefined_variable` | 10 | 114 |
| `sema/check/main_signature.rs` | `bad_main_signature` | 593 | 113 |
| `link.rs` | `check_linked_requires_a_nul_terminated_interpreter_path` | 1811 | 110 |
| `codegen.rs` | `emit_function` | 987 | 109 |
| `sema/check/binding_use.rs` | `statement` | 133 | 109 |
| `parser/argument_help.rs` | `eof_help_with_outer` | 1328 | 107 |
| `sema/check/checker.rs` | `infer` | 894 | 107 |
| `parser/mod.rs` | `scan_function_signatures` | 187 | 102 |
| `driver.rs` | `build` | 97 | 101 |
| `link.rs` | `check_linked_rejects_an_entry_point_outside_an_executable_segment` | 1706 | 101 |
| `sema/check/diagnostic.rs` | `print_value_required_in` | 384 | 100 |

## Reading the numbers

- The counts are a snapshot of the revision above. The script is the
  source of truth: regenerate them on the revision being compared rather
  than trusting this table as current.
- A long function is not automatically a defect; this page lists them so a
  review can see where the mass is. The seven functions named in the M1
  code-quality review (`arguments`, `main_call_shape`, `name_use_in`,
  `wrong_argument_count`, `bad_binary_operands`,
  `eof_argument_list_help`, `print_where_value_in`) were split during the
  P1 pass; their entry points and helpers are below 100 lines.
- Build-time and runtime measurements are separate: see
  [the AOT build measurement](builds.md) for the CI job and its methods.
