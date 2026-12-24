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


def rust_tokens(text: str) -> list[tuple[str, str]]:
    """Splits Rust source into tokens, dropping comments.

    Each token is (kind, value) where kind is one of ident, str, rawstr,
    punct or other. Line comments and nested block comments produce no
    token; ordinary, byte and C strings are one str token whose value is
    its raw contents with escapes intact, and r"..." / r#"..."# strings are
    one rawstr token. Because a comment starts only outside a string and a
    string starts only outside a comment, a /* inside a line comment or a
    quote inside a comment cannot corrupt the scan (recheck17 P2-03..05).
    """
    tokens: list[tuple[str, str]] = []
    i = 0
    n = len(text)
    while i < n:
        ch = text[i]
        if ch.isspace():
            i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            end = text.find("\n", i)
            i = n if end < 0 else end + 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            i += 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth += 1
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    i += 2
                else:
                    i += 1
            continue
        raw_prefix = 0
        if ch == "r":
            raw_prefix = 1
        elif ch in ("b", "c") and i + 1 < n and text[i + 1] == "r":
            raw_prefix = 2
        if raw_prefix:
            cursor = i + raw_prefix
            hashes = 0
            while cursor < n and text[cursor] == "#":
                hashes += 1
                cursor += 1
            if cursor < n and text[cursor] == '"':
                cursor += 1
                start = cursor
                closing = '"' + "#" * hashes
                end = text.find(closing, cursor)
                if end < 0:
                    end = n
                tokens.append(("rawstr", text[start:end]))
                i = end + len(closing)
                continue
        if ch == '"' or (ch in ("b", "c") and i + 1 < n and text[i + 1] == '"'):
            cursor = i + 1 if ch == '"' else i + 2
            start = cursor
            while cursor < n:
                if text[cursor] == "\\":
                    cursor += 2
                    continue
                if text[cursor] == '"':
                    break
                cursor += 1
            tokens.append(("str", text[start:cursor]))
            i = min(cursor + 1, n)
            continue
        if ch == "b" and i + 1 < n and text[i + 1] == "'":
            cursor = i + 2
            if cursor < n and text[cursor] == "\\":
                cursor += 2
            else:
                cursor += 1
            if cursor < n and text[cursor] == "'":
                cursor += 1
            tokens.append(("other", ""))
            i = cursor
            continue
        if ch == "'":
            cursor = i + 1
            closed = False
            if cursor < n and text[cursor] == "\\":
                cursor += 2
                limit = min(n, cursor + 8)
                while cursor < limit and text[cursor] not in ("'", "\n"):
                    cursor += 1
                if cursor < n and text[cursor] == "'":
                    cursor += 1
                    closed = True
            elif cursor + 1 < n and text[cursor] != "'" and text[cursor + 1] == "'":
                cursor += 2
                closed = True
            if closed:
                tokens.append(("other", ""))
                i = cursor
            else:
                i += 1
            continue
        if ch.isalpha() or ch == "_":
            start = i
            i += 1
            while i < n and (text[i].isalnum() or text[i] == "_"):
                i += 1
            tokens.append(("ident", text[start:i]))
            continue
        if ch.isdigit():
            start = i
            i += 1
            while i < n and (text[i].isalnum() or text[i] == "_"):
                i += 1
            tokens.append(("other", text[start:i]))
            continue
        tokens.append(("punct", ch))
        i += 1
    return tokens


def skip_macro_tree(tokens: list[tuple[str, str]], index: int) -> int | None:
    """Index just past a macro call whose ident is at index, or None.

    A macro invocation such as stringify!(...) or macro_rules! name { ... }
    is one token tree passed to the macro; its contents are not code that
    runs, so the scans skip it whole (recheck17 P2-07).
    """
    if index >= len(tokens) or tokens[index][0] != "ident":
        return None
    cursor = index + 1
    if cursor >= len(tokens) or tokens[cursor] != ("punct", "!"):
        return None
    cursor += 1
    if cursor < len(tokens) and tokens[cursor][0] == "ident":
        cursor += 1
    if cursor >= len(tokens) or tokens[cursor][0] != "punct":
        return None
    pairs = {"(": ")", "[": "]", "{": "}"}
    opener = tokens[cursor][1]
    if opener not in pairs:
        return None
    closer = pairs[opener]
    depth = 0
    while cursor < len(tokens):
        if tokens[cursor] == ("punct", opener):
            depth += 1
        elif tokens[cursor] == ("punct", closer):
            depth -= 1
            if depth == 0:
                return cursor + 1
        cursor += 1
    return None


def function_body(tokens: list[tuple[str, str]], name: str) -> list[tuple[str, str]] | None:
    """Returns the token list of the body of the fn named name, or None."""
    i = 0
    while i + 2 < len(tokens):
        if (
            tokens[i] == ("ident", "fn")
            and tokens[i + 1] == ("ident", name)
            and tokens[i + 2] == ("punct", "(")
        ):
            cursor = i + 2
            depth = 0
            while cursor < len(tokens):
                if tokens[cursor] == ("punct", "("):
                    depth += 1
                elif tokens[cursor] == ("punct", ")"):
                    depth -= 1
                elif depth == 0 and tokens[cursor] == ("punct", "{"):
                    start = cursor
                    braces = 0
                    while cursor < len(tokens):
                        if tokens[cursor] == ("punct", "{"):
                            braces += 1
                        elif tokens[cursor] == ("punct", "}"):
                            braces -= 1
                            if braces == 0:
                                return tokens[start : cursor + 1]
                        cursor += 1
                    return tokens[start:]
                cursor += 1
        i += 1
    return None


def test_declarations(path: Path) -> set[str]:
    """Returns the names of the #[test] functions in one Rust test file.

    The source is tokenized, so a #[test] inside a line comment, a nested
    block comment, a string literal or a macro token tree is not a
    declaration. A declaration is fn NAME( preceded by an attribute block
    containing #[test]; other attributes such as #[cfg(unix)] may appear
    before or after, and pub, async or unsafe may sit between the attribute
    and fn (recheck17 P2-05).
    """
    tokens = rust_tokens(path.read_text(encoding="utf-8"))
    names: set[str] = set()
    pending_test = False
    i = 0
    while i < len(tokens):
        kind, value = tokens[i]
        if kind == "punct" and value == "{":
            pending_test = False
            i += 1
            continue
        if kind == "punct" and value == "#" and i + 1 < len(tokens) and tokens[i + 1] == ("punct", "["):
            cursor = i + 2
            inner_depth = 1
            inner: list[tuple[str, str]] = []
            while cursor < len(tokens) and inner_depth:
                k2, v2 = tokens[cursor]
                if k2 == "punct" and v2 == "[":
                    inner_depth += 1
                elif k2 == "punct" and v2 == "]":
                    inner_depth -= 1
                    if inner_depth == 0:
                        break
                inner.append((k2, v2))
                cursor += 1
            if inner == [("ident", "test")]:
                pending_test = True
            i = cursor + 1
            continue
        if pending_test and kind == "ident" and value in ("pub", "unsafe", "async"):
            i += 1
            continue
        if pending_test and kind == "ident" and value == "fn":
            if i + 2 < len(tokens) and tokens[i + 1][0] == "ident" and tokens[i + 2] == ("punct", "("):
                names.add(tokens[i + 1][1])
            pending_test = False
            i += 1
            continue
        macro_end = skip_macro_tree(tokens, i)
        if macro_end is not None:
            pending_test = False
            i = macro_end
            continue
        if not (kind == "punct" and value == ";"):
            pending_test = False
        i += 1
    return names


def decode_m1_text(raw: str) -> str:
    """Decodes the M1 string escapes strictly.

    Only \\n, \\t, \\r, \\0, \\\\ and \\" are accepted; any other escape raises
    ValueError instead of silently dropping the backslash, so a guide value
    cannot compare equal to different bytes (recheck17 P2-04).
    """
    out: list[str] = []
    i = 0
    while i < len(raw):
        ch = raw[i]
        if ch != "\\":
            out.append(ch)
            i += 1
            continue
        if i + 1 >= len(raw):
            raise ValueError("lone backslash at the end of a literal")
        nxt = raw[i + 1]
        escapes = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"'}
        if nxt not in escapes:
            raise ValueError("unsupported escape \\" + nxt)
        out.append(escapes[nxt])
        i += 2
    return "".join(out)


def decode_literal(token: tuple[str, str]) -> str:
    """Decodes a string literal token; raises ValueError on an escape
    outside the M1 set."""
    kind, raw = token
    if kind == "rawstr":
        return raw
    if kind == "str":
        return decode_m1_text(raw)
    raise ValueError("not a string literal")


def call_string_arguments(tokens: list[tuple[str, str]], call: int) -> list[tuple[str, str] | None]:
    """Returns each top-level argument of the call at call as a string token."""
    cursor = call + 1
    if cursor >= len(tokens) or tokens[cursor] != ("punct", "("):
        return []
    cursor += 1
    depth = 0
    args: list[list[tuple[str, str]]] = []
    current: list[tuple[str, str]] = []
    while cursor < len(tokens):
        kind, value = tokens[cursor]
        if kind == "punct" and value in "([{":
            depth += 1
        elif kind == "punct" and value in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif kind == "punct" and value == "," and depth == 0:
            args.append(current)
            current = []
            cursor += 1
            continue
        current.append((kind, value))
        cursor += 1
    if current or args:
        args.append(current)
    result: list[tuple[str, str] | None] = []
    for arg in args:
        if len(arg) == 1 and arg[0][0] in ("str", "rawstr"):
            result.append(arg[0])
        else:
            result.append(None)
    return result


def loads_fixture(tokens: list[tuple[str, str]], fixture: str) -> bool:
    """Whether a fixture-loading helper is called with fixture in tokens.

    Macro token trees are skipped whole, so a loader name passed to a macro
    (for example inside `stringify!`) is not a load.
    """
    index = 0
    while index < len(tokens):
        macro_end = skip_macro_tree(tokens, index)
        if macro_end is not None:
            index = macro_end
            continue
        kind, value = tokens[index]
        if kind == "ident" and value in ("build_and_run_fixture", "copy_fixture", "check_golden"):
            args = call_string_arguments(tokens, index)
            slot = 0 if value in ("build_and_run_fixture", "check_golden") else 1
            if len(args) > slot and args[slot] is not None:
                try:
                    if decode_literal(args[slot]) == fixture:
                        return True
                except ValueError:
                    pass
        index += 1
    return False


def asserted_outputs(path: Path, test: str, fixture: str) -> list[str]:
    """Returns the stdout literals a test asserts for a fixture's own run.

    The test body is tokenized. Only let NAME = build_and_run_fixture("...")
    or let NAME = copy_fixture(..., "...") binds NAME to the fixture it
    passes; a later let NAME = ... or NAME = ... ends that binding. An
    assert_ran or assert_trapped on NAME counts only while NAME still holds
    that loader result, so a trap fixture cannot borrow the stdout of a
    later successful run (recheck17 P2-04).
    """
    tokens = function_body(rust_tokens(path.read_text(encoding="utf-8")), test)
    if tokens is None:
        return []
    bindings: dict[str, str | None] = {}
    results: list[str] = []
    i = 0
    while i < len(tokens):
        kind, value = tokens[i]
        if kind == "ident" and value == "let":
            cursor = i + 1
            if cursor < len(tokens) and tokens[cursor] == ("ident", "mut"):
                cursor += 1
            if (
                cursor + 2 < len(tokens)
                and tokens[cursor][0] == "ident"
                and tokens[cursor + 1] == ("punct", "=")
            ):
                var = tokens[cursor][1]
                bound: str | None = None
                rhs = cursor + 2
                if tokens[rhs][0] == "ident" and tokens[rhs][1] in ("build_and_run_fixture", "copy_fixture"):
                    args = call_string_arguments(tokens, rhs)
                    slot = 0 if tokens[rhs][1] == "build_and_run_fixture" else 1
                    if len(args) > slot and args[slot] is not None:
                        try:
                            bound = decode_literal(args[slot])
                        except ValueError:
                            bound = None
                bindings[var] = bound
                i = cursor + 1
                continue
        if (
            kind == "ident"
            and i + 1 < len(tokens)
            and tokens[i + 1] == ("punct", "=")
            and not (i > 0 and tokens[i - 1] == ("ident", "fn"))
        ):
            if value in bindings:
                bindings[value] = None
            i += 1
            continue
        if kind == "ident" and value == "assert_ran":
            parsed = parse_assert(tokens, i, with_status=True)
            if parsed is not None:
                var, literal = parsed
                if bindings.get(var) == fixture and literal is not None:
                    results.append(decode_literal(literal))
            i += 1
            continue
        if kind == "ident" and value == "assert_trapped":
            parsed = parse_assert(tokens, i, with_status=False)
            if parsed is not None:
                var, literal = parsed
                if bindings.get(var) == fixture and literal is not None:
                    results.append(decode_literal(literal))
            i += 1
            continue
        i += 1
    return results


def parse_assert(
    tokens: list[tuple[str, str]], call: int, with_status: bool
) -> tuple[str, tuple[str, str] | None] | None:
    """Parses assert_ran(&var, status, "stdout") or assert_trapped(&var, "out")."""
    cursor = call + 1
    if cursor >= len(tokens) or tokens[cursor] != ("punct", "("):
        return None
    cursor += 1
    if cursor < len(tokens) and tokens[cursor] == ("punct", "&"):
        cursor += 1
    if cursor >= len(tokens) or tokens[cursor][0] != "ident":
        return None
    var = tokens[cursor][1]
    cursor += 1
    if cursor >= len(tokens) or tokens[cursor] != ("punct", ","):
        return None
    cursor += 1
    if with_status:
        if cursor >= len(tokens):
            return None
        cursor += 1
        if cursor >= len(tokens) or tokens[cursor] != ("punct", ","):
            return None
        cursor += 1
    if cursor >= len(tokens) or tokens[cursor][0] not in ("str", "rawstr"):
        return None
    return var, tokens[cursor]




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
            body_tokens = function_body(
                rust_tokens(test_path.read_text(encoding="utf-8")), test_name
            )
            if not loads_fixture(body_tokens or [], fixture):
                fail(
                    f"docs/guide.md line {number}: {reference} does not load {fixture}; "
                    "a `No stdout` row must name the test that exercises its fixture"
                )
            continue
        literal = re.fullmatch(r"`([^`]*)`", expected_cell)
        if not literal:
            fail(
                f"docs/guide.md line {number}: expected stdout must be one backticked "
                "literal or start with `No stdout`"
            )
            continue
        try:
            want = decode_m1_text(literal.group(1))
        except ValueError as exc:
            fail(f"docs/guide.md line {number}: expected stdout is not a valid literal: {exc}")
            continue
        try:
            outputs = asserted_outputs(test_path, test_name, fixture)
        except ValueError as exc:
            fail(f"docs/guide.md line {number}: {reference} has an unsupported literal escape: {exc}")
            continue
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
