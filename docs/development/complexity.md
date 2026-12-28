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

Recorded at commit `c98b7ec` (`main`), 2026-12-29, with the script above:

| Metric | Value |
| --- | ---: |
| Files | 27 |
| Lines | 20,919 |
| Functions | 600 |
| Functions at or over 100 lines | 25 |

### Files by size

| File | Lines | Functions | Longest function | Long functions |
| --- | ---: | ---: | ---: | ---: |
| `link.rs` | 2,486 | 66 | 207 | 5 |
| `codegen.rs` | 2,338 | 86 | 181 | 3 |
| `sema/check/name_diagnostic.rs` | 1,914 | 48 | 93 | 0 |
| `parser/eof.rs` | 1,863 | 64 | 131 | 3 |
| `parser/argument_help.rs` | 1,732 | 44 | 95 | 0 |
| `sema/check/operator_diagnostic.rs` | 1,241 | 30 | 94 | 0 |
| `sema/check/diagnostic.rs` | 1,087 | 25 | 125 | 4 |
| `sema/check/checker.rs` | 1,003 | 24 | 138 | 3 |
| `parser/mod.rs` | 993 | 35 | 102 | 1 |
| `lexer.rs` | 808 | 26 | 83 | 0 |
| `sema/check/main_signature.rs` | 806 | 19 | 114 | 2 |
| `sema/check/operand_context.rs` | 645 | 17 | 73 | 0 |
| `driver.rs` | 514 | 19 | 101 | 1 |
| `sema/check.rs` | 487 | 12 | 77 | 0 |
| `diag.rs` | 484 | 21 | 28 | 0 |
| `sema/check/binding_use.rs` | 437 | 10 | 109 | 1 |
| `parser/statements.rs` | 425 | 13 | 80 | 0 |
| `parser/expressions.rs` | 419 | 9 | 129 | 1 |
| `sema/check/flow.rs` | 377 | 10 | 87 | 0 |
| `ast.rs` | 280 | 2 | 17 | 0 |
| `hir.rs` | 235 | 5 | 17 | 0 |
| `parser/arguments.rs` | 133 | 1 | 118 | 1 |
| `sema/check/declaration_diagnostic.rs` | 66 | 5 | 13 | 0 |
| `sema/check/scope.rs` | 64 | 6 | 7 | 0 |
| `main.rs` | 42 | 3 | 13 | 0 |
| `lib.rs` | 27 | 0 | 0 | 0 |
| `sema/mod.rs` | 13 | 0 | 0 | 0 |

### Functions at or over 100 lines

The 25 functions, longest first:

| File | Function | Line | Lines |
| --- | --- | ---: | ---: |
| `link.rs` | `link` | 406 | 207 |
| `link.rs` | `check_linked` | 809 | 192 |
| `codegen.rs` | `generate` | 89 | 181 |
| `link.rs` | `check_linked_rejects_a_truncated_or_invalid_elf_header` | 1339 | 181 |
| `sema/check/checker.rs` | `expected_let_init` | 352 | 138 |
| `parser/eof.rs` | `eof_grouped_value_tail` | 590 | 131 |
| `parser/expressions.rs` | `primary` | 290 | 129 |
| `parser/eof.rs` | `eof_group_end_help_for_position` | 819 | 127 |
| `sema/check/diagnostic.rs` | `string_outside_print` | 835 | 125 |
| `sema/check/checker.rs` | `statement` | 47 | 124 |
| `sema/check/diagnostic.rs` | `print_where_value_operand_cut` | 552 | 121 |
| `codegen.rs` | `emit_write_all` | 851 | 120 |
| `sema/check/diagnostic.rs` | `unit_where_value_operand_cut` | 202 | 120 |
| `parser/arguments.rs` | `arguments` | 15 | 118 |
| `sema/check/main_signature.rs` | `visit_main_uses` | 100 | 114 |
| `sema/check/main_signature.rs` | `bad_main_signature` | 630 | 114 |
| `link.rs` | `check_linked_requires_a_nul_terminated_interpreter_path` | 1811 | 110 |
| `codegen.rs` | `emit_function` | 987 | 109 |
| `sema/check/binding_use.rs` | `statement` | 133 | 109 |
| `sema/check/checker.rs` | `infer` | 896 | 107 |
| `parser/mod.rs` | `scan_function_signatures` | 187 | 102 |
| `driver.rs` | `build` | 97 | 101 |
| `link.rs` | `check_linked_rejects_an_entry_point_outside_an_executable_segment` | 1706 | 101 |
| `parser/eof.rs` | `eof_completion` | 137 | 100 |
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
