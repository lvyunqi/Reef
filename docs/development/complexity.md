# Source complexity baseline

This page records a reproducible baseline for the size and shape of the
Reef compiler sources, alongside the [AOT build
measurements](builds.md). The default `measure_complexity.py` report is an
observation, while `measure_complexity.py --check` is a CI gate: the
ratchet in `scripts/complexity-ratchet.json` forbids files already over
2000 lines from growing further, forbids new files from reaching 2000
lines, and forbids new functions from reaching 100 lines.

## Running the measurement

From a checkout of the revision being compared:

```text
python3 scripts/measure_complexity.py
python3 scripts/measure_complexity.py --json
python3 scripts/measure_complexity.py --check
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

Recorded at commit `606f8c2` (`main`), 2026-12-30, with the script above:

| Metric | Value |
| --- | ---: |
| Files | 29 |
| Lines | 24,772 |
| Functions | 758 |
| Functions at or over 100 lines | 3 |

### Files by size

| File | Lines | Functions | Longest function | Long functions |
| --- | ---: | ---: | ---: | ---: |
| `link.rs` | 2,609 | 77 | 181 | 3 |
| `codegen.rs` | 2,725 | 101 | 95 | 0 |
| `parser/eof.rs` | 2,077 | 76 | 88 | 0 |
| `parser/argument_help.rs` | 2,005 | 55 | 89 | 0 |
| `sema/check/name_diagnostic.rs` | 2,000 | 49 | 93 | 0 |
| `sema/check/checker.rs` | 1,541 | 48 | 88 | 0 |
| `sema/check/diagnostic.rs` | 1,424 | 38 | 98 | 0 |
| `sema/check/operator_diagnostic.rs` | 1,315 | 31 | 94 | 0 |
| `parser/mod.rs` | 1,200 | 46 | 95 | 0 |
| `lexer.rs` | 1,008 | 31 | 83 | 0 |
| `sema/check/main_signature.rs` | 864 | 29 | 89 | 0 |
| `diag.rs` | 772 | 27 | 41 | 0 |
| `sema/check/operand_context.rs` | 645 | 17 | 73 | 0 |
| `sema/check/flow.rs` | 610 | 16 | 83 | 0 |
| `parser/statements.rs` | 596 | 18 | 80 | 0 |
| `driver.rs` | 577 | 21 | 83 | 0 |
| `sema/check.rs` | 535 | 13 | 91 | 0 |
| `sema/check/binding_use.rs` | 523 | 14 | 90 | 0 |
| `parser/expressions.rs` | 498 | 13 | 96 | 0 |
| `ast.rs` | 307 | 2 | 17 | 0 |
| `hir.rs` | 295 | 5 | 17 | 0 |
| `source.rs` | 187 | 9 | 31 | 0 |
| `parser/arguments.rs` | 155 | 3 | 69 | 0 |
| `sema/check/declaration_diagnostic.rs` | 91 | 7 | 13 | 0 |
| `edition.rs` | 65 | 3 | 9 | 0 |
| `sema/check/scope.rs` | 64 | 6 | 7 | 0 |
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

## Complexity ratchet (CI gate)

The `repo-checks` job runs `python3 scripts/measure_complexity.py --check`
against `scripts/complexity-ratchet.json` and unit-tests the script with
`python3 scripts/test_measure_complexity.py`:

- `large_files` records the current line count of every file at or above
  `file_line_threshold` (2000). Those files may only shrink; a file not in
  the map that reaches the threshold fails CI.
- `allowed_long_functions` maps each function permitted to be at or over
  `FUNCTION_LINE_THRESHOLD` (100) lines to its current length cap; those
  functions may only shrink. Adding a long function fails CI; extract helpers
  instead.
- `file_caps` records per-file line caps for existing large modules below the
  hard 2000-line limit (`file_cap_min_lines`, currently 1200 lines). Files in
  `file_caps` may shrink or be removed (lowering their entry or deleting it in
  the same pull request) but may not grow past their recorded cap without
  splitting the module.

All three maps (`large_files`, `allowed_long_functions` and `file_caps`) are currently
`{}`: every scanned file is below 1,200 lines (and below 2,000 lines) and every
function is below 100 lines.

## Incremental complexity monitoring

Absolute caps alone do not show how much a pull request shifts code mass. On
every `pull_request` build, `repo-checks` also runs:

```text
python3 scripts/measure_complexity.py --base "$BASE_SHA" --summary-file "$GITHUB_STEP_SUMMARY"
```

`--base <ref>` reads the baseline revision's `compiler/src` blobs directly
from git objects (`git ls-tree` / `git show`), without touching the working
tree, and computes `diff_reports(current, base)` using the exact same file and
function rules as the hard ratchet (skipping `tests.rs` and `tests/`
directories). It appends a summary table (source lines, file count, function
count, changed/added/removed file counts and the 20 largest per-file line
changes) to `GITHUB_STEP_SUMMARY` (or standard output when `--summary-file`
is omitted), and prints non-blocking GitHub Actions `::warning::` annotations
for files whose line count grew by more than `--warn-growth-lines` (default
100 lines). Splitting a large file into new modules moves line counts without
creating warnings as long as individual file deltas stay moderate, while
concentrated growth is surfaced directly on the pull request checks page.
