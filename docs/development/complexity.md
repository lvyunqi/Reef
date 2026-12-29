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

Recorded at commit `357a102` (`main`), 2026-12-29, with the script above:

| Metric | Value |
| --- | ---: |
| Files | 29 |
| Lines | 22,888 |
| Functions | 713 |
| Functions at or over 100 lines | 3 |

### Files by size

| File | Lines | Functions | Longest function | Long functions |
| --- | ---: | ---: | ---: | ---: |
| `link.rs` | 2,609 | 77 | 181 | 3 |
| `codegen.rs` | 2,496 | 96 | 95 | 0 |
| `parser/eof.rs` | 1,971 | 74 | 88 | 0 |
| `sema/check/name_diagnostic.rs` | 1,914 | 48 | 93 | 0 |
| `parser/argument_help.rs` | 1,911 | 53 | 93 | 0 |
| `sema/check/operator_diagnostic.rs` | 1,315 | 31 | 94 | 0 |
| `sema/check/diagnostic.rs` | 1,211 | 30 | 98 | 0 |
| `sema/check/checker.rs` | 1,210 | 42 | 88 | 0 |
| `parser/mod.rs` | 1,170 | 45 | 95 | 0 |
| `lexer.rs` | 966 | 29 | 83 | 0 |
| `sema/check/main_signature.rs` | 799 | 27 | 92 | 0 |
| `sema/check/operand_context.rs` | 645 | 17 | 73 | 0 |
| `diag.rs` | 618 | 24 | 35 | 0 |
| `driver.rs` | 577 | 21 | 83 | 0 |
| `sema/check.rs` | 527 | 13 | 91 | 0 |
| `parser/expressions.rs` | 471 | 12 | 96 | 0 |
| `sema/check/binding_use.rs` | 450 | 12 | 77 | 0 |
| `parser/statements.rs` | 447 | 14 | 80 | 0 |
| `sema/check/flow.rs` | 377 | 10 | 87 | 0 |
| `ast.rs` | 285 | 2 | 17 | 0 |
| `hir.rs` | 281 | 5 | 17 | 0 |
| `source.rs` | 187 | 9 | 31 | 0 |
| `parser/arguments.rs` | 155 | 3 | 69 | 0 |
| `sema/check/declaration_diagnostic.rs` | 91 | 7 | 13 | 0 |
| `sema/check/scope.rs` | 64 | 6 | 7 | 0 |
| `edition.rs` | 57 | 3 | 9 | 0 |
| `main.rs` | 42 | 3 | 13 | 0 |
| `lib.rs` | 29 | 0 | 0 | 0 |
| `sema/mod.rs` | 13 | 0 | 0 | 0 |

### Functions at or over 100 lines

The 3 functions, longest first:

| File | Function | Line | Lines |
| --- | --- | ---: | ---: |
| `link.rs` | `check_linked_rejects_a_truncated_or_invalid_elf_header` | 1462 | 181 |
| `link.rs` | `check_linked_requires_a_nul_terminated_interpreter_path` | 1934 | 110 |
| `link.rs` | `check_linked_rejects_an_entry_point_outside_an_executable_segment` | 1829 | 101 |

## Reading the numbers

- The counts are a snapshot of the revision above. The script is the
  source of truth: regenerate them on the revision being compared rather
  than trusting this table as current.
- A long function is not automatically a defect; this page lists them so a
  review can see where the mass is. The seven functions named in the M1
  code-quality review (`arguments`, `main_call_shape`, `name_use_in`,
  `wrong_argument_count`, `bad_binary_operands`,
  `eof_argument_list_help`, `print_where_value_in`) were split during the
  P1 pass; their entry points and helpers are below 100 lines. Later
  passes split the remaining diagnostic, checker, parser, codegen, driver
  and link functions, so at this revision the only functions at or over
  100 lines are `#[test]` functions in `link.rs`'s test module; no
  production function is at or over the threshold.
- Build-time and runtime measurements are separate: see
  [the AOT build measurement](builds.md) for the CI job and its methods.
