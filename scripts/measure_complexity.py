"""Report and gate source-size and function-length baselines for Reef.

Default output is observational; ``--check`` enforces the ratchet recorded in
``scripts/complexity-ratchet.json``: files at or above the size threshold may
only shrink, no new file may cross the size threshold, and no new function may
reach the 100-line threshold. See docs/development/complexity.md.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE_ROOT = ROOT / "compiler" / "src"
EXCLUDED_FILES = {"tests.rs"}
FUNCTION_LINE_THRESHOLD = 100
FILE_LINE_RATCHET_THRESHOLD = 2000
DEFAULT_RATCHET = Path(__file__).resolve().parent / "complexity-ratchet.json"
FN_RE = re.compile(
    r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:const\s+)?fn\s+(\w+)"
)


def strip_code(line: str) -> str:
    """Return `line` with string, char literals and line comments removed."""
    out: list[str] = []
    i = 0
    n = len(line)
    while i < n:
        ch = line[i]
        if ch == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if ch == '"':
            i += 1
            while i < n:
                if line[i] == "\\":
                    i += 2
                    continue
                if line[i] == '"':
                    i += 1
                    break
                i += 1
            continue
        if ch == "'":
            # A char literal has a closing quote two or three chars later;
            # a lifetime such as '''a has none and stays in the code.
            if i + 2 < n and line[i + 1] != "\\" and line[i + 2] == "'":
                i += 3
                continue
            if i + 3 < n and line[i + 1] == "\\" and line[i + 3] == "'":
                i += 4
                continue
        out.append(ch)
        i += 1
    return "".join(out)


def functions_in(lines: list[str]) -> list[tuple[str, int, int]]:
    """Return (name, start line, length) for every function in `lines`."""
    found: list[tuple[str, int, int]] = []
    i = 0
    n = len(lines)
    while i < n:
        match = FN_RE.match(lines[i])
        if match:
            depth = 0
            started = False
            j = i
            while j < n:
                code = strip_code(lines[j])
                depth += code.count("{") - code.count("}")
                if "{" in code:
                    started = True
                if started and depth <= 0:
                    break
                j += 1
            found.append((match.group(2), i + 1, j - i + 1))
            i = j + 1
        else:
            i += 1
    return found


def collect(source_root: Path) -> dict[str, object]:
    files: list[dict[str, object]] = []
    functions: list[dict[str, object]] = []
    total_lines = 0
    for path in sorted(source_root.rglob("*.rs")):
        if path.name in EXCLUDED_FILES or "tests" in path.parts:
            continue
        lines = path.read_text(encoding="utf-8").splitlines()
        rel = path.relative_to(source_root).as_posix()
        fns = functions_in(lines)
        total_lines += len(lines)
        files.append(
            {
                "path": rel,
                "lines": len(lines),
                "functions": len(fns),
                "max_function_lines": max((length for _, _, length in fns), default=0),
                "long_functions": sum(
                    1 for _, _, length in fns if length >= FUNCTION_LINE_THRESHOLD
                ),
            }
        )
        for name, start, length in fns:
            if length >= FUNCTION_LINE_THRESHOLD:
                functions.append(
                    {"path": rel, "name": name, "line": start, "length": length}
                )
    functions.sort(key=lambda item: (-item["length"], item["path"], item["line"]))
    files.sort(key=lambda item: (-item["lines"], item["path"]))
    return {
        "source_root": "compiler/src",
        "excluded": sorted(EXCLUDED_FILES),
        "threshold": FUNCTION_LINE_THRESHOLD,
        "totals": {
            "files": len(files),
            "lines": total_lines,
            "functions": sum(int(item["functions"]) for item in files),
            "long_functions": len(functions),
        },
        "files": files,
        "functions": functions,
    }


def as_markdown(report: dict[str, object]) -> str:
    totals = report["totals"]
    lines = [
        "# Reef compiler source complexity",
        "",
        "Observational measurement, not a gate. Run from a checkout of the",
        "revision being compared:",
        "",
        "```text",
        "python3 scripts/measure_complexity.py",
        "python3 scripts/measure_complexity.py --json",
        "```",
        "",
        "Scope: `compiler/src/**/*.rs`, excluding `tests.rs` and test",
        "directories. A function's length runs from its `fn` signature line to",
        "its closing brace; braces inside strings, char literals and line",
        "comments are ignored. `FUNCTION_LINE_THRESHOLD` is",
        f"{report['threshold']} lines.",
        "",
        "## Totals",
        "",
        "| Metric | Value |",
        "| --- | ---: |",
        f"| Files | {totals['files']} |",
        f"| Lines | {totals['lines']} |",
        f"| Functions | {totals['functions']} |",
        f"| Functions at or over {report['threshold']} lines | {totals['long_functions']} |",
        "",
        "## Files by size",
        "",
        "| File | Lines | Functions | Longest function | Long functions |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for item in report["files"]:
        lines.append(
            f"| `{item['path']}` | {item['lines']} | {item['functions']} |"
            f" {item['max_function_lines']} | {item['long_functions']} |"
        )
    lines += [
        "",
        f"## Functions at or over {report['threshold']} lines",
        "",
    ]
    if report["functions"]:
        lines += ["| File | Function | Line | Lines |", "| --- | --- | ---: | ---: |"]
        for item in report["functions"]:
            lines.append(
                f"| `{item['path']}` | `{item['name']}` | {item['line']} | {item['length']} |"
            )
    else:
        lines.append("None.")
    lines.append("")
    return "\n".join(lines)


def diff_reports(
    current: dict[str, object], base: dict[str, object]
) -> dict[str, object]:
    """Computes incremental line and function changes from `base` to `current`."""
    base_files = {str(f["path"]): f for f in base["files"]}
    cur_files = {str(f["path"]): f for f in current["files"]}
    paths = sorted(set(base_files) | set(cur_files))
    file_deltas = []
    added_files = 0
    removed_files = 0
    for path in paths:
        b = base_files.get(path)
        c = cur_files.get(path)
        b_lines = int(b["lines"]) if b else 0
        c_lines = int(c["lines"]) if c else 0
        delta = c_lines - b_lines
        if b is None and c is not None:
            added_files += 1
        elif b is not None and c is None:
            removed_files += 1
        if delta != 0 or b is None or c is None:
            file_deltas.append(
                {
                    "path": path,
                    "base_lines": b_lines,
                    "current_lines": c_lines,
                    "delta_lines": delta,
                    "base_max_fn": int(b["max_function_lines"]) if b else 0,
                    "current_max_fn": int(c["max_function_lines"]) if c else 0,
                }
            )
    file_deltas.sort(key=lambda item: (-abs(int(item["delta_lines"])), str(item["path"])))
    base_totals = base["totals"]
    cur_totals = current["totals"]
    return {
        "base_lines": int(base_totals["lines"]),
        "current_lines": int(cur_totals["lines"]),
        "base_files": int(base_totals["files"]),
        "current_files": int(cur_totals["files"]),
        "base_functions": int(base_totals["functions"]),
        "current_functions": int(cur_totals["functions"]),
        "delta_lines": int(cur_totals["lines"]) - int(base_totals["lines"]),
        "delta_files_count": int(cur_totals["files"]) - int(base_totals["files"]),
        "delta_functions_count": int(cur_totals["functions"]) - int(base_totals["functions"]),
        "added_files": added_files,
        "removed_files": removed_files,
        "changed_files": sum(1 for item in file_deltas if int(item["delta_lines"]) != 0),
        "files": file_deltas,
    }


def collect_from_git(ref: str, source_rel: str = "compiler/src") -> dict[str, object]:
    """Collects a complexity report for `ref` using `git ls-tree` and `git show`.

    Reads blobs directly from git objects without touching the working tree
    or creating temporary files.
    """
    ls = subprocess.run(
        ["git", "ls-tree", "-r", "--name-only", ref, "--", source_rel],
        capture_output=True,
        text=True,
        check=True,
    )
    paths = []
    for rel in ls.stdout.splitlines():
        if not rel.endswith(".rs"):
            continue
        parts = pathlib_pure_parts(rel)
        if "tests.rs" in parts[-1:] or "tests" in parts[:-1]:
            continue
        paths.append(rel)
    files: list[dict[str, object]] = []
    functions: list[dict[str, object]] = []
    total_lines = 0
    for rel in sorted(paths):
        blob = subprocess.run(
            ["git", "show", f"{ref}:{rel}"],
            capture_output=True,
            check=True,
        ).stdout.decode("utf-8")
        lines = blob.splitlines()
        inner_rel = rel[len(source_rel) + 1 :] if rel.startswith(source_rel + "/") else rel
        fns = functions_in(lines)
        total_lines += len(lines)
        files.append(
            {
                "path": inner_rel,
                "lines": len(lines),
                "functions": len(fns),
                "max_function_lines": max((length for _, _, length in fns), default=0),
                "long_functions": sum(
                    1 for _, _, length in fns if length >= FUNCTION_LINE_THRESHOLD
                ),
            }
        )
        for name, start, length in fns:
            if length >= FUNCTION_LINE_THRESHOLD:
                functions.append(
                    {"path": inner_rel, "name": name, "line": start, "length": length}
                )
    functions.sort(key=lambda item: (-item["length"], item["path"], item["line"]))
    files.sort(key=lambda item: (-item["lines"], item["path"]))
    return {
        "source_root": source_rel,
        "excluded": sorted(EXCLUDED_FILES),
        "threshold": FUNCTION_LINE_THRESHOLD,
        "totals": {
            "files": len(files),
            "lines": total_lines,
            "functions": sum(int(item["functions"]) for item in files),
            "long_functions": len(functions),
        },
        "files": files,
        "functions": functions,
    }


def pathlib_pure_parts(rel: str) -> tuple[str, ...]:
    return tuple(rel.split("/"))


def delta_markdown(delta: dict[str, object], base_ref: str) -> str:
    lines = [
        "## Source complexity delta",
        "",
        f"Compared against `{base_ref}` (`measure_complexity.py` scope: `compiler/src` excluding `tests.rs` and `tests/` directories).",
        "",
        "| Metric | Base | Current | Delta |",
        "| --- | ---: | ---: | ---: |",
        f"| Source lines | {delta['base_lines']} | {delta['current_lines']} | {int(delta['delta_lines']):+d} |",
        f"| Source files | {delta['base_files']} | {delta['current_files']} | {int(delta['delta_files_count']):+d} |",
        f"| Functions | {delta['base_functions']} | {delta['current_functions']} | {int(delta['delta_functions_count']):+d} |",
        "",
        f"Changed files: {delta['changed_files']} (added {delta['added_files']}, removed {delta['removed_files']}).",
        "",
    ]
    top = [item for item in delta["files"] if int(item["delta_lines"]) != 0][:20]
    if top:
        lines += [
            "| File | Base lines | Current lines | Delta lines |",
            "| --- | ---: | ---: | ---: |",
        ]
        for item in top:
            lines.append(
                f"| `{item['path']}` | {item['base_lines']} | {item['current_lines']} | {int(item['delta_lines']):+d} |"
            )
    else:
        lines.append("No per-file line changes in scope.")
    lines.append("")
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--source-root",
        type=Path,
        default=SOURCE_ROOT,
        help="directory holding the Rust sources (default: compiler/src)",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="print the report as JSON instead of Markdown",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="fail when the complexity ratchet regresses",
    )
    parser.add_argument(
        "--ratchet",
        type=Path,
        default=DEFAULT_RATCHET,
        help="path to the complexity ratchet baseline JSON",
    )
    parser.add_argument(
        "--base",
        default=None,
        help="git ref to compare against for incremental complexity monitoring",
    )
    parser.add_argument(
        "--summary-file",
        type=Path,
        default=None,
        help="append incremental complexity markdown to this summary file (e.g. GITHUB_STEP_SUMMARY)",
    )
    parser.add_argument(
        "--warn-growth-lines",
        type=int,
        default=100,
        help="emit a non-blocking growth warning when a file gains more than this many lines",
    )
    args = parser.parse_args()
    report = collect(args.source_root)
    if args.check:
        problems = check_ratchet(report, load_ratchet(args.ratchet))
        if problems:
            for problem in problems:
                print(f"complexity ratchet: {problem}")
            return 1
        print("complexity ratchet: passed")
    if args.base is not None:
        base_report = collect_from_git(args.base)
        delta = diff_reports(report, base_report)
        md = delta_markdown(delta, args.base)
        if args.summary_file is not None:
            with args.summary_file.open("a", encoding="utf-8") as handle:
                handle.write(md)
        else:
            print(md, end="")
        for item in delta["files"]:
            growth = int(item["delta_lines"])
            if growth > args.warn_growth_lines and not args.json:
                print(
                    f"::warning file=compiler/src/{item['path']}::complexity grew by {growth} lines "
                    f"({item['base_lines']} -> {item['current_lines']}) relative to {args.base}; "
                    "consider splitting responsibilities"
                )
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(as_markdown(report), end="")
    return 0



def load_ratchet(path: Path) -> dict[str, object]:
    """Loads the JSON ratchet baseline file."""
    with path.open(encoding="utf-8") as handle:
        return json.load(handle)


def check_ratchet(
    report: dict[str, object], ratchet: dict[str, object]
) -> list[str]:
    """Checks `report` against `ratchet`, returning one message per violation."""
    problems: list[str] = []
    threshold = int(ratchet["file_line_threshold"])
    allowed_files: dict[str, int] = {
        str(k): int(v) for k, v in ratchet["large_files"].items()
    }
    allowed_long: dict[str, int] = {
        str(k): int(v) for k, v in ratchet["allowed_long_functions"].items()
    }
    file_caps: dict[str, int] = {
        str(k): int(v) for k, v in ratchet.get("file_caps", {}).items()
    }

    for item in report["files"]:
        path = str(item["path"])
        lines = int(item["lines"])
        if path in allowed_files:
            cap = allowed_files[path]
            if lines > cap:
                problems.append(
                    f"`{path}` grew to {lines} lines (baseline {cap}); split it into smaller modules"
                )
        elif lines >= threshold:
            problems.append(
                f"`{path}` reached {lines} lines (threshold {threshold}) without a baseline entry"
            )
        if path in file_caps and lines > file_caps[path]:
            problems.append(
                f"`{path}` grew to {lines} lines (file cap {file_caps[path]}); split it instead of growing a large module"
            )

    for fn in report["functions"]:
        key = f"{fn['path']}::{fn['name']}"
        length = int(fn["length"])
        if key not in allowed_long:
            problems.append(
                f"`{key}` has {length} lines (threshold {report['threshold']}) and is not in the baseline"
            )
        elif length > allowed_long[key]:
            problems.append(
                f"`{key}` grew to {length} lines (baseline {allowed_long[key]}); extract helpers instead"
            )
    return problems


if __name__ == "__main__":
    raise SystemExit(main())
