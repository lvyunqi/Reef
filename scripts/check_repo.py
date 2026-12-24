#!/usr/bin/env python3
"""Repository checks for Reef. Run only in CI; see CONTRIBUTING.md."""

from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
errors: list[str] = []


def fail(message: str) -> None:
    errors.append(message)


def tracked_files() -> list[Path]:
    result = subprocess.run(
        ["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True
    )
    return [ROOT / p for p in result.stdout.decode("utf-8").split("\0") if p]


REQUIRED = [
    "README.md",
    "LICENSE",
    "GOVERNANCE.md",
    "CONTRIBUTING.md",
    "CODE_OF_CONDUCT.md",
    "SECURITY.md",
    "CHANGELOG.md",
    ".editorconfig",
    ".gitattributes",
    "docs/README.md",
    "docs/guide.md",
    "docs/STANDARDS.md",
    "docs/rfcs/README.md",
    "docs/rfcs/0000-template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/workflows/ci.yml",
    ".github/dependabot.yml",
    "scripts/check_repo.py",
]

for rel in REQUIRED:
    if not (ROOT / rel).is_file():
        fail(f"required file is missing: {rel}")

files = tracked_files()

# Text encoding and formatting.
for path in files:
    rel = path.relative_to(ROOT).as_posix()
    try:
        raw = path.read_bytes()
    except OSError as exc:
        fail(f"{rel}: cannot read: {exc}")
        continue
    if raw.startswith(b"\xef\xbb\xbf"):
        fail(f"{rel}: UTF-8 byte order mark is not allowed")
    if b"\x00" in raw:
        continue  # binary file
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        fail(f"{rel}: not valid UTF-8: {exc}")
        continue
    if "\r" in text:
        fail(f"{rel}: CR line ending found; use LF")
    if text and not text.endswith("\n"):
        fail(f"{rel}: file must end with a newline")
    if text.endswith("\n\n"):
        fail(f"{rel}: file must end with a single newline")
    for number, line in enumerate(text.split("\n"), 1):
        if line != line.rstrip(" \t"):
            fail(f"{rel}:{number}: trailing whitespace")
            break

# Relative Markdown links.
LINK = re.compile(r"\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
for path in files:
    if path.suffix.lower() != ".md":
        continue
    rel = path.relative_to(ROOT).as_posix()
    text = path.read_text(encoding="utf-8")
    for match in LINK.finditer(text):
        target = match.group(1)
        if target.startswith(("http://", "https://", "mailto:", "kit:")):
            continue
        target = target.split("#", 1)[0]
        if not target:
            continue
        resolved = (path.parent / target).resolve()
        if not resolved.exists():
            fail(f"{rel}: broken relative link: {match.group(1)}")

# Limit this check to the M1 guide. Early proposals reuse these numbers.
guide = ROOT / "docs/guide.md"
if guide.is_file():
    definitions = {
        number
        for chapter in files
        if chapter.parent == ROOT / "docs/spec" and chapter.suffix == ".md"
        for number in re.findall(
            r"^\*\*(REQ-[0-9]{3})\.\*\*", chapter.read_text(encoding="utf-8"), re.M
        )
    }
    references = set(re.findall(r"\bREQ-[0-9]+\b", guide.read_text(encoding="utf-8")))
    for number in sorted(references - definitions):
        fail(f"docs/guide.md: undefined M1 requirement {number}")

# The M1 guide's task set must stay traceable: every row names a fixture
# that exists and a test that exists, and the row's expected stdout must
# equal the exact literal the named test compares against that fixture's run
# (docs/development/roadmap.md, M1 order 4).
FIXTURE_DIR = ROOT / "compiler" / "tests" / "fixtures"
TEST_DIR = ROOT / "compiler" / "tests"
NO_STDOUT = "No stdout"


TASK_TABLE_HEADER = [
    "Task",
    "Fixture",
    "Expected stdout",
    "CI evidence",
]


def table_cells(line: str) -> list[str]:
    """Splits one pipe-delimited table row into trimmed cells.

    Only the single outer pipe on each side is a delimiter, so a padded row
    such as `| a | b | c | d ||` keeps its empty trailing cell and fails the
    shape check instead of being trimmed into a valid one.
    """
    stripped = line.strip()
    if stripped.startswith("|"):
        stripped = stripped[1:]
    if stripped.endswith("|"):
        stripped = stripped[:-1]
    return [cell.strip() for cell in stripped.split("|")]


def guide_task_rows(text: str) -> tuple[list[tuple[str, str, str, int]], list[str]]:
    """Returns the guide's task rows and the line numbers of malformed ones.

    The task set is the table with the `Task | Fixture | Expected stdout |
    CI evidence` header. Every body row must have four cells, a backticked
    fixture in the fixture column and a backticked `tests/<file>.rs::<test>`
    reference in the evidence column; any other shape is reported, so a
    misplaced or padded row cannot silently drop out of the check. Lines
    outside that table are not task rows, and a table with no header is
    reported as missing.
    """
    lines = text.split("\n")
    header_at = None
    for index, line in enumerate(lines):
        if line.strip().startswith("|") and table_cells(line) == TASK_TABLE_HEADER:
            header_at = index
            break
    if header_at is None:
        return [], ["missing the | Task | Fixture | Expected stdout | CI evidence | header"]
    rows: list[tuple[str, str, str, int]] = []
    malformed: list[str] = []
    seen_separator = False
    for index in range(header_at + 1, len(lines)):
        line = lines[index]
        if not line.strip().startswith("|"):
            if "|" in line and (".rf" in line or "`tests/" in line):
                malformed.append(
                    f"line {index + 1}: task row must start and end with |"
                )
            break
        number = index + 1
        cells = table_cells(line)
        if not seen_separator:
            separator_cell = all(set(cell) <= {"-", ":"} and cell for cell in cells)
            if separator_cell and len(cells) == len(TASK_TABLE_HEADER):
                seen_separator = True
                continue
            malformed.append(f"line {number}: expected the table separator row")
            break
        if len(cells) != 4:
            malformed.append(
                f"line {number}: task row must have four cells, found {len(cells)}"
            )
            continue
        task, fixture_cell, expected, evidence = cells
        if any(".rf" in cell for cell in (task, expected, evidence)):
            malformed.append(
                f"line {number}: a .rf name outside the fixture column means the cells are misplaced"
            )
            continue
        if not (
            fixture_cell.startswith("`")
            and fixture_cell.endswith("`")
            and fixture_cell.count("`") == 2
        ):
            malformed.append(
                f"line {number}: fixture cell must be one backticked name"
            )
            continue
        fixture = fixture_cell.strip("`")
        if "/" in fixture or not fixture.endswith(".rf"):
            malformed.append(
                f"line {number}: fixture must be a bare .rf file name: {fixture_cell}"
            )
            continue
        if not (
            evidence.startswith("`")
            and evidence.endswith("`")
            and evidence.count("`") == 2
        ):
            malformed.append(f"line {number}: CI evidence must be backticked")
            continue
        reference = evidence.strip("`")
        if not reference.startswith("tests/") or reference.count("::") != 1:
            malformed.append(
                f"line {number}: CI evidence must be tests/<file>.rs::<test>"
            )
            continue
        file_part = reference.split("::", 1)[0]
        if not (TEST_DIR / file_part.split("/", 1)[1]).is_file():
            malformed.append(
                f"line {number}: CI evidence names a missing test file: {reference}"
            )
            continue
        if not task:
            malformed.append(f"line {number}: task cell is empty")
            continue
        rows.append((fixture, expected, reference, number))
    if not seen_separator:
        malformed.append("missing the task table separator row")
    return rows, malformed


def test_declarations(path: Path) -> set[str]:
    """Returns the names of the #[test] functions in one Rust test file.

    A declaration is a line starting with `fn NAME(` whose attribute block
    immediately above contains exactly `#[test]`. Comments are stripped by
    skipping block comments, so a `#[test]` inside one is not a declaration.
    """
    text = path.read_text(encoding="utf-8")
    stripped = []
    i = 0
    while i < len(text):
        if text.startswith("/*", i):
            depth = 1
            i += 2
            while i < len(text) and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            stripped.append(" ")
            continue
        stripped.append(text[i])
        i += 1
    lines = "".join(stripped).split("\n")
    names: set[str] = set()
    for index, line in enumerate(lines):
        if not line.startswith("fn ") or "(" not in line:
            continue
        above = index
        is_test = False
        while above > 0:
            candidate = lines[above - 1].strip()
            if not candidate.startswith("#["):
                break
            if candidate == "#[test]":
                is_test = True
            above -= 1
        if is_test:
            names.add(line[3 : line.index("(")].strip())
    return names


def unescape_rust_literal(raw: str) -> str:
    """Decodes the escapes documented for M1 string literals."""
    out = []
    i = 0
    while i < len(raw):
        ch = raw[i]
        if ch != "\\" or i + 1 >= len(raw):
            out.append(ch)
            i += 1
            continue
        nxt = raw[i + 1]
        if nxt == "n":
            out.append("\n")
        elif nxt == "t":
            out.append("\t")
        elif nxt == "r":
            out.append("\r")
        elif nxt == "0":
            out.append("\0")
        elif nxt == "\\":
            out.append("\\")
        elif nxt == '"':
            out.append('"')
        else:
            out.append(nxt)
        i += 2
    return "".join(out)


def asserted_outputs(path: Path, test: str, fixture: str) -> list[str]:
    """Returns the stdout literals a test asserts for a fixture's run, in order.

    A run is bound to the fixture by its literal argument: the helper call
    passes the fixture name, and the assertion right after it names stdout.
    Only an `assert_ran(&run, 0, "...")` on that run is read; a test that
    compares bytes or uses another helper yields an empty list for the fixture.
    """
    text = path.read_text(encoding="utf-8")
    start = text.find("fn " + test + "(")
    if start < 0:
        return []
    end = text.find("\n}\n", start)
    body = text[start:] if end < 0 else text[start : end + 3]
    results: list[str] = []
    # Find each helper call that names the fixture, then the next assertion.
    pattern = re.compile(
        r'(?:build_and_run_fixture|copy_fixture)\([^)]*"' + re.escape(fixture) + r'"[^)]*\)'
    )
    for match in pattern.finditer(body):
        tail = body[match.end() :]
        asserted = re.search(
            r'assert_ran\(\s*&run\s*,\s*0\s*,\s*"((?:[^"\\]|\\.)*)"', tail
        )
        if asserted:
            results.append(unescape_rust_literal(asserted.group(1)))
            continue
        trapped = re.search(
            r'assert_trapped\(\s*&run\s*,\s*"((?:[^"\\]|\\.)*)"', tail
        )
        if trapped:
            results.append(unescape_rust_literal(trapped.group(1)))
    return results


if guide.is_file():
    guide_text = guide.read_text(encoding="utf-8")
    task_rows, malformed = guide_task_rows(guide_text)
    for problem in malformed:
        fail(f"docs/guide.md: {problem}")
    if len(task_rows) < 8:
        fail(
            "docs/guide.md: the task set must name at least 8 fixture rows; "
            f"found {len(task_rows)}"
        )
    seen: set[tuple[str, str]] = set()
    test_cache: dict[tuple[Path, str], set[str]] = {}
    for fixture, expected_cell, reference, number in task_rows:
        if (fixture, reference) in seen:
            fail(f"docs/guide.md line {number}: duplicate task row for {fixture} and {reference}")
        seen.add((fixture, reference))
        if not (FIXTURE_DIR / fixture).is_file():
            fail(f"docs/guide.md line {number}: task fixture does not exist: {fixture}")
            continue
        file_part, test_name = reference.split("::", 1)
        test_path = TEST_DIR / file_part.split("/", 1)[1]
        key = (test_path, test_name)
        if key not in test_cache:
            test_cache[key] = test_declarations(test_path) if test_path.is_file() else set()
        if test_name not in test_cache[key]:
            fail(f"docs/guide.md line {number}: task names a missing test: {reference}")
            continue
        if expected_cell.startswith(NO_STDOUT):
            continue
        literal = re.fullmatch(r"`([^`]*)`", expected_cell)
        if not literal:
            fail(
                f"docs/guide.md line {number}: expected stdout must be one backticked "
                "literal or start with `No stdout`"
            )
            continue
        want = unescape_rust_literal(literal.group(1))
        outputs = asserted_outputs(test_path, test_name, fixture)
        if not outputs:
            fail(
                f"docs/guide.md line {number}: {reference} asserts no stdout literal "
                f"for {fixture}; write `No stdout` if there is none"
            )
            continue
        if want not in outputs:
            fail(
                f"docs/guide.md line {number}: {fixture} lists {want!r}, but {reference} "
                f"asserts {outputs[0]!r}"
            )

# Require a link for each RFC record, including drafts.
rfc_index = ROOT / "docs/rfcs/README.md"
if rfc_index.is_file():
    indexed = {
        link.group(1).split("#", 1)[0]
        for link in LINK.finditer(rfc_index.read_text(encoding="utf-8"))
    }
    for record in files:
        if (
            record.parent == rfc_index.parent
            and re.fullmatch(r"[0-9]{4}-.+\.md", record.name)
            and record.name != "0000-template.md"
            and record.name not in indexed
        ):
            fail(f"docs/rfcs/README.md: missing link to {record.name}")

# YAML syntax.
try:
    import yaml
except ImportError:
    fail("PyYAML is not installed; cannot validate YAML files")
    yaml = None
if yaml is not None:
    for path in files:
        if path.suffix.lower() not in (".yml", ".yaml"):
            continue
        rel = path.relative_to(ROOT).as_posix()
        try:
            yaml.safe_load(path.read_text(encoding="utf-8"))
        except yaml.YAMLError as exc:
            fail(f"{rel}: invalid YAML: {exc}")

# Workflow actions are pinned to full commit SHAs.
USES = re.compile(r"^\s*-?\s*uses:\s*(\S+)")
for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml")):
    rel = path.relative_to(ROOT).as_posix()
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        match = USES.match(line)
        if not match:
            continue
        action = match.group(1)
        if action.startswith("./"):
            continue
        if "@" not in action:
            fail(f"{rel}:{number}: action is not pinned: {action}")
            continue
        ref = action.rsplit("@", 1)[1]
        if not re.fullmatch(r"[0-9a-f]{40}", ref):
            fail(f"{rel}:{number}: action must be pinned to a full commit SHA: {action}")

# Conventional Commits pull request title.
TYPES = r"feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert"
TITLE = re.compile(
    r"^(?:" + TYPES + r")(?:\([a-z0-9][a-z0-9./-]*\))?!?: [a-z0-9`\"'(\[{$#][^\r\n]*$"
)
event = os.environ.get("EVENT_NAME", "")
if event == "pull_request":
    title = os.environ.get("PR_TITLE", "")
    if not title:
        fail("PR_TITLE is empty on a pull_request event")
    else:
        if not TITLE.match(title):
            fail(
                "pull request title must follow Conventional Commits 1.0.0, "
                f"for example `docs: clarify the RFC template`: {title!r}"
            )
        if title.endswith("."):
            fail("pull request title must not end with a period")
        if len(title) > 72:
            fail(f"pull request title is {len(title)} characters; keep it to 72 or fewer")

if errors:
    print(f"repo-checks: {len(errors)} problem(s) found", file=sys.stderr)
    for item in errors:
        print(f"  - {item}", file=sys.stderr)
    sys.exit(1)

print(f"repo-checks: passed ({len(files)} tracked files checked)")
