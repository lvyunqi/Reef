#!/usr/bin/env python3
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
    args = parser.parse_args()
    report = collect(args.source_root)
    if args.check:
        problems = check_ratchet(report, load_ratchet(args.ratchet))
        if problems:
            for problem in problems:
                print(f"complexity ratchet: {problem}")
            return 1
        print("complexity ratchet: passed")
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
