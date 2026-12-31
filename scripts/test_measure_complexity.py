#!/usr/bin/env python3
"""Unit tests for scripts/measure_complexity.py ratchet and delta logic.

Pure standard-library tests: build temporary source trees and ratchet JSON
files and invoke `measure_complexity.py` as a subprocess. Run in CI alongside
`--check`.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "measure_complexity.py"


def run_tool(source_root: Path, ratchet: Path, *extra: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [
            sys.executable,
            str(SCRIPT),
            "--source-root",
            str(source_root),
            "--ratchet",
            str(ratchet),
            *extra,
        ],
        capture_output=True,
        text=True,
        check=False,
    )


def write_tree(root: Path, files: dict[str, str]) -> Path:
    src = root / "src"
    for rel, body in files.items():
        target = src / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(body, encoding="utf-8", newline="\n")
    return src


def write_ratchet(root: Path, data: dict[str, object]) -> Path:
    path = root / "ratchet.json"
    path.write_text(json.dumps(data), encoding="utf-8", newline="\n")
    return path


def fn_lines(name: str, count: int) -> str:
    inner = "\n".join("    let _x = 1;" for _ in range(max(0, count - 2)))
    return f"fn {name}() {{\n{inner}\n}}\n"


class ComplexityRatchetTests(unittest.TestCase):
    def test_file_caps_block_growth_but_allow_shrink(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = write_tree(
                root,
                {
                    "big.rs": fn_lines("a", 30) + fn_lines("b", 30),
                    "small.rs": fn_lines("c", 10),
                    "tests.rs": fn_lines("t", 150),
                    "tests/nested.rs": fn_lines("t2", 150),
                },
            )
            ratchet = write_ratchet(
                root,
                {
                    "file_line_threshold": 2000,
                    "file_caps": {"big.rs": 60},
                    "large_files": {},
                    "allowed_long_functions": {},
                },
            )
            ok = run_tool(src, ratchet, "--check")
            self.assertEqual(ok.returncode, 0, ok.stdout)

            # Shrink big.rs: allowed.
            (src / "big.rs").write_text(fn_lines("a", 50), encoding="utf-8")
            shrank = run_tool(src, ratchet, "--check")
            self.assertEqual(shrank.returncode, 0, shrank.stdout)

            # Grow big.rs past its cap of 60: rejected.
            (src / "big.rs").write_text(fn_lines("a", 62), encoding="utf-8")
            grew = run_tool(src, ratchet, "--check")
            self.assertEqual(grew.returncode, 1, grew.stdout)
            self.assertIn("file cap 60", grew.stdout)

    def test_long_function_threshold_and_baseline_enforced(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = write_tree(root, {"mod.rs": fn_lines("long_fn", 100)})
            ratchet = write_ratchet(
                root,
                {
                    "file_line_threshold": 2000,
                    "file_caps": {},
                    "large_files": {},
                    "allowed_long_functions": {},
                },
            )
            bad = run_tool(src, ratchet, "--check")
            self.assertEqual(bad.returncode, 1, bad.stdout)
            self.assertIn("mod.rs::long_fn", bad.stdout)

            # At 99 lines it passes.
            (src / "mod.rs").write_text(fn_lines("long_fn", 99), encoding="utf-8")
            ok = run_tool(src, ratchet, "--check")
            self.assertEqual(ok.returncode, 0, ok.stdout)

    def test_diff_reports_and_delta_markdown_helpers(self) -> None:
        sys.path.insert(0, str(SCRIPT.parent))
        import importlib.util

        spec = importlib.util.spec_from_file_location("measure_complexity", SCRIPT)
        assert spec is not None and spec.loader is not None
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)

        base = {
            "totals": {"lines": 100, "files": 2, "functions": 4, "long_functions": 0},
            "files": [
                {"path": "a.rs", "lines": 60, "max_function_lines": 30},
                {"path": "gone.rs", "lines": 40, "max_function_lines": 20},
            ],
        }
        cur = {
            "totals": {"lines": 150, "files": 2, "functions": 5, "long_functions": 0},
            "files": [
                {"path": "a.rs", "lines": 120, "max_function_lines": 40},
                {"path": "new.rs", "lines": 30, "max_function_lines": 15},
            ],
        }
        delta = mod.diff_reports(cur, base)
        self.assertEqual(delta["delta_lines"], 50)
        self.assertEqual(delta["added_files"], 1)
        self.assertEqual(delta["removed_files"], 1)
        self.assertEqual(delta["changed_files"], 3)
        self.assertEqual(delta["files"][0]["path"], "a.rs")
        self.assertEqual(delta["files"][0]["delta_lines"], 60)

        with tempfile.TemporaryDirectory() as tmp:
            summary = Path(tmp) / "summary.md"
            summary.write_text("existing\n", encoding="utf-8")
            src = write_tree(Path(tmp), {"a.rs": fn_lines("f", 5)})
            ratchet = write_ratchet(
                Path(tmp),
                {
                    "file_line_threshold": 2000,
                    "file_caps": {},
                    "large_files": {},
                    "allowed_long_functions": {},
                },
            )
            # Test summary-file writing against current HEAD (git available in repo).
            proc = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--source-root",
                    str(src),
                    "--ratchet",
                    str(ratchet),
                    "--base",
                    "HEAD",
                    "--summary-file",
                    str(summary),
                ],
                cwd=str(SCRIPT.parent.parent),
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            text = summary.read_text(encoding="utf-8")
            self.assertTrue(text.startswith("existing\n"))
            self.assertIn("## Source complexity delta", text)


if __name__ == "__main__":
    unittest.main()
