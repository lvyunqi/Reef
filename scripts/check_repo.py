#!/usr/bin/env python3
"""Repository checks for Reef. Run only in CI; see CONTRIBUTING.md."""

from __future__ import annotations

import bisect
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


# Unicode XID_Start and XID_Continue ranges, read from the shared table
# scripts/xid_ranges.txt. The Rust scanner in compiler/tests/diagnostics.rs
# reads the same file, so both scanners agree on identifier characters
# regardless of the Python or Rust toolchain's own Unicode version.
XID_START_RANGES: list[tuple[int, int]] = []
XID_CONTINUE_RANGES: list[tuple[int, int]] = []


def _load_xid_ranges() -> None:
    path = Path(__file__).resolve().parent / "xid_ranges.txt"
    section: list[tuple[int, int]] | None = None
    declared: int | None = None
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("start "):
            declared = int(line.split()[1])
            section = XID_START_RANGES
            continue
        if line.startswith("continue "):
            if declared != len(XID_START_RANGES):
                raise ValueError("xid_ranges.txt: start range count mismatch")
            declared = int(line.split()[1])
            section = XID_CONTINUE_RANGES
            continue
        low, high = line.split("-")
        assert section is not None
        section.append((int(low, 16), int(high, 16)))
    if declared != len(XID_CONTINUE_RANGES):
        raise ValueError("xid_ranges.txt: continue range count mismatch")


def _in_ranges(ranges: list[tuple[int, int]], ch: str) -> bool:
    code = ord(ch)
    index = bisect.bisect_right(ranges, (code, 0x110000)) - 1
    return index >= 0 and ranges[index][0] <= code <= ranges[index][1]


def is_rust_ident_start(ch: str) -> bool:
    return ch == "_" or _in_ranges(XID_START_RANGES, ch)


def is_rust_ident_continue(ch: str) -> bool:
    return ch == "_" or _in_ranges(XID_CONTINUE_RANGES, ch)


_load_xid_ranges()


def rust_tokens(text: str) -> list[tuple[str, str]]:
    """Splits Rust source into tokens, dropping comments.

    Each token is (kind, value) where kind is one of ident, str, rawstr,
    punct or other. Line comments and nested block comments produce no
    token; ordinary, byte and C strings are one str token whose value is
    its raw contents with escapes intact, and r"..." / r#"..."# strings are
    one rawstr token. Because a comment starts only outside a string and a
    string starts only outside a comment, a /* inside a line comment or a
    quote inside a comment cannot corrupt the scan.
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
            # A raw identifier `r#keyword` is one identifier token, distinct
            # from the keyword: `r#if!(...)` stays a macro call and does not
            # hit the keyword exclusions. Exactly one `#`
            # opens a raw identifier; `r#"` stays a raw string.
            if (
                i + 2 < n
                and text[i + 1] == "#"
                and text[i + 2] != "#"
                and is_rust_ident_start(text[i + 2])
            ):
                start = i + 2
                i += 2
                while i < n and is_rust_ident_continue(text[i]):
                    i += 1
                tokens.append(("rawident", text[start:i]))
                continue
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
                # A lifetime or loop label apostrophe is kept as its own
                # token so `break 'outer || {}` can be told apart from
                # `break flag || {}`, a live disjunction.
                tokens.append(("punct", "'"))
                i += 1
            continue
        if is_rust_ident_start(ch):
            start = i
            i += 1
            while i < n and is_rust_ident_continue(text[i]):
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
    runs, so the scans skip it whole.
    """
    if index >= len(tokens) or tokens[index][0] not in ("ident", "rawident"):
        return None
    # A keyword followed by `!` is an operator, not a macro invocation
    # (`if !build_and_run_fixture(n)...`). A raw identifier
    # such as `r#if!` is a macro name, not the keyword.
    if tokens[index][0] == "ident" and tokens[index][1] in (
        "if", "while", "match", "return", "let", "else", "loop", "for",
        "in", "break", "continue", "move", "unsafe", "as", "mut", "ref",
    ):
        return None
    cursor = index + 1
    if cursor >= len(tokens) or tokens[cursor] != ("punct", "!"):
        return None
    cursor += 1
    if (
        tokens[index][1] == "macro_rules"
        and cursor < len(tokens)
        and tokens[cursor][0] in ("ident", "rawident")
    ):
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
    """Returns the body tokens of the item-scope fn named name, or None.

    Declaration and body come from one item walk (`collect_items`): an item
    under a cfg that is always false contributes nothing, so the body of a
    disabled same-named item is never paired with an enabled declaration,
    and two enabled items of the same name yield no body at all
    The walk descends into mod blocks and skips every
    function body, so a nested fn with the same name is not taken for the
    test and an inner item cannot supply the body. The body is the token
    slice between the opening brace and its matching closing brace.
    """
    names: set[str] = set()
    bodies: dict[str, list[tuple[str, str]] | None] = {}
    collect_items(tokens, 0, len(tokens), names, bodies)
    return bodies.get(name)


def group_end(tokens: list[tuple[str, str]], open_at: int) -> int | None:
    """Returns the index just past the group that opens at open_at, or None.

    Parentheses, brackets and braces are matched separately, so an unbalanced
    delimiter of another kind inside the group cannot end it early.
    """
    if open_at >= len(tokens) or tokens[open_at][0] != "punct":
        return None
    opener = tokens[open_at][1]
    closer = {"(": ")", "[": "]", "{": "}"}.get(opener)
    if closer is None:
        return None
    depth = 0
    index = open_at
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value == opener:
            depth += 1
        elif kind == "punct" and value == closer:
            depth -= 1
            if depth == 0:
                return index + 1
        index += 1
    return None


def item_body(tokens: list[tuple[str, str]], start: int) -> tuple[str, int | None]:
    """Reads the signature of the fn whose name sits at start.

    Returns (kind, index) where kind is "brace" with the index of the body's
    opening brace, "declaration" for a signature that ends in a semicolon, or
    "unsupported" when the signature cannot be read by groups alone.

    Parameters, generic parameters and any delimited group in a type are
    skipped whole, so operators in an array length or a return type cannot
    open or close the body.
    """
    index = start
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value == "{":
            return "brace", index
        if kind == "punct" and value == ";":
            return "declaration", None
        if kind == "punct" and value in "([":
            after = group_end(tokens, index)
            if after is None:
                return "unsupported", None
            index = after
            continue
        if kind == "punct" and value == "<":
            index += 1
            angles = 1
            while index < len(tokens) and angles:
                kind2, value2 = tokens[index]
                if kind2 == "punct" and value2 in "([{":
                    after = group_end(tokens, index)
                    if after is None:
                        return "unsupported", None
                    index = after
                    continue
                if kind2 == "punct" and value2 == "-" and index + 1 < len(tokens) and tokens[index + 1] == ("punct", ">"):
                    index += 2
                    continue
                if kind2 == "punct" and value2 == "<":
                    angles += 1
                elif kind2 == "punct" and value2 == ">":
                    angles -= 1
                index += 1
            if angles:
                return "unsupported", None
            continue
        if kind in ("ident", "rawident") and index > start and index + 1 < len(tokens) and tokens[index + 1] == ("punct", "!"):
            after = skip_macro_tree(tokens, index)
            if after is None:
                return "unsupported", None
            index = after
            continue
        index += 1
    return "unsupported", None


def attribute_list(tokens: list[tuple[str, str]], name: str) -> list[tuple[str, str]] | None:
    """Returns the token list inside name(...) of an attribute, or None.

    `#[cfg(any())]` gives the tokens of `any()`; a form without a parenthesised
    argument such as `#[test]` returns None.
    """
    if len(tokens) < 3 or tokens[0] != ("ident", name) or tokens[1] != ("punct", "("):
        return None
    close = group_end(tokens, 1)
    if close is None or close != len(tokens):
        return None
    return tokens[2:-1]


def cfg_is_false(inner: list[tuple[str, str]]) -> bool:
    """Whether a cfg attribute is always false, so its item never compiles.

    all(), any(), not(), true and false are evaluated; any other predicate
    depends on the target or the build configuration and is treated as
    enabled.
    """
    return cfg_value(inner) is False


def attribute_is_disabled(attr: list[tuple[str, str]]) -> bool:
    """Whether a `#[cfg(...)]` or `#[cfg_attr(cond, cfg(...))]` removes an item.

    A `cfg_attr` whose condition is statically true applies its attribute,
    so `cfg_attr(all(), cfg(any()))` disables the item; a condition that is
    unknown is treated as enabled.
    """
    if not attr or attr[0][0] != "ident":
        return False
    if attr[0][1] == "cfg":
        inner = attribute_list(attr, "cfg")
        return inner is not None and cfg_is_false(inner)
    if attr[0][1] == "cfg_attr":
        inner = attribute_list(attr, "cfg_attr")
        if inner is None:
            return False
        items = split_cfg_items(inner)
        if len(items) < 2:
            return False
        cond = items[0]
        if cfg_value(cond) is not True:
            return False
        return any(attribute_is_disabled(item) for item in items[1:])
    return False


def cfg_value(tokens: list[tuple[str, str]]) -> bool | None:
    """Evaluates a cfg predicate when its truth is known, else None."""
    if not tokens or tokens[0][0] != "ident":
        return None
    # A single optional trailing comma is valid in a cfg attribute list and
    # in a bare boolean: `cfg(false,)` is still always false.
    if len(tokens) > 1 and tokens[-1] == ("punct", ","):
        tokens = tokens[:-1]
    word = tokens[0][1]
    rest = tokens[1:]
    if not rest:
        if word == "true":
            return True
        if word == "false":
            return False
        return None
    if rest[0] != ("punct", "("):
        return None
    close = group_end(rest, 0)
    if close is None or any(token != ("punct", ",") for token in rest[close:]):
        return None
    inner = rest[1 : close - 1]
    items = split_cfg_items(inner)
    if word == "all":
        unknown = False
        for item in items:
            if not item:
                continue
            value = cfg_value(item)
            if value is False:
                return False
            if value is None:
                unknown = True
        return None if unknown else True
    if word == "any":
        unknown = False
        for item in items:
            if not item:
                continue
            value = cfg_value(item)
            if value is True:
                return True
            if value is None:
                unknown = True
        return None if unknown else False
    if word == "not":
        items = [item for item in items if item]
        if len(items) != 1:
            return None
        value = cfg_value(items[0])
        return None if value is None else (not value)
    return None


def split_cfg_items(tokens: list[tuple[str, str]]) -> list[list[tuple[str, str]]]:
    """Splits the inside of a cfg list at its top-level commas."""
    items: list[list[tuple[str, str]]] = []
    start = 0
    index = 0
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value in "([{":
            after = group_end(tokens, index)
            if after is not None:
                index = after
                continue
        if kind == "punct" and value == ",":
            items.append(tokens[start:index])
            start = index + 1
        index += 1
    if start < len(tokens) or items:
        items.append(tokens[start:])
    return items


def declared_tests_in(tokens: list[tuple[str, str]], start: int, end: int, names: set[str]) -> None:
    """Collects the enabled #[test] fn names in the item scope tokens[start:end]."""
    bodies: dict[str, list[tuple[str, str]] | None] = {}
    collect_items(tokens, start, end, names, bodies)


def cfg_is_false_inner(attr: list[tuple[str, str]]) -> bool:
    """Whether an inner `#![...]` attribute is a cfg that is always false."""
    return attribute_is_disabled(attr)


def collect_items(
    tokens: list[tuple[str, str]],
    start: int,
    end: int,
    names: set[str],
    bodies: dict[str, list[tuple[str, str]] | None],
) -> None:
    """Walks the item scope once for test declarations and fn bodies.

    One pass records a name and its body from the same item, so a guide row
    can never pair a declaration with another item's evidence. An item under
    a cfg that is always false, or after an inner `#![cfg(...)]` that is
    always false, contributes nothing, and visibility words such as `pub`
    keep the pending cfg. Two enabled items with
    the same name are ambiguous: no body is credited for that name.
    """
    pending_test = False
    disabled = False
    i = start
    while i < end:
        kind, value = tokens[i]
        if (
            kind == "punct"
            and value == "#"
            and i + 2 < end
            and tokens[i + 1] == ("punct", "!")
            and tokens[i + 2] == ("punct", "[")
        ):
            close = group_end(tokens, i + 2)
            if close is None:
                return
            if cfg_is_false_inner(tokens[i + 3 : close - 1]):
                return
            pending_test = False
            disabled = False
            i = close
            continue
        if kind == "punct" and value == "#" and i + 1 < end and tokens[i + 1] == ("punct", "["):
            close = group_end(tokens, i + 1)
            if close is not None and close <= end:
                inner = tokens[i + 2 : close - 1]
                if inner == [("ident", "test")]:
                    pending_test = True
                if attribute_is_disabled(inner):
                    disabled = True
                i = close
                continue
        if kind == "ident" and value in ("pub", "unsafe", "async"):
            i += 1
            if value == "pub" and i < end and tokens[i] == ("punct", "("):
                after = group_end(tokens, i)
                if after is not None:
                    i = after
            continue
        if kind == "ident" and value == "fn":
            named = i + 1 < end and tokens[i + 1][0] in ("ident", "rawident")
            name = tokens[i + 1][1] if named else ""
            if (
                named
                and i + 2 < end
                and tokens[i + 2] == ("punct", "(")
                and pending_test
                and not disabled
            ):
                names.add(name)
            item_disabled = disabled
            pending_test = False
            disabled = False
            body_kind, open_at = item_body(tokens, i + 2)
            if body_kind == "brace" and open_at is not None:
                after = group_end(tokens, open_at)
                if not item_disabled and named:
                    if after is None:
                        bodies[name] = None
                        return
                    if name in bodies:
                        bodies[name] = None
                    else:
                        bodies[name] = tokens[open_at:after]
                if after is None:
                    return
                i = after
                continue
            if body_kind == "unsupported":
                if not item_disabled and named:
                    bodies[name] = None
                return
            i += 1
            continue
        if kind == "ident" and value == "mod":
            if i + 2 < end and tokens[i + 1][0] == "ident" and tokens[i + 2] == ("punct", "{"):
                after = group_end(tokens, i + 2)
                if after is not None:
                    if not disabled:
                        collect_items(tokens, i + 3, after - 1, names, bodies)
                    pending_test = False
                    disabled = False
                    i = after
                    continue
        if kind in ("ident", "rawident"):
            after = skip_macro_tree(tokens, i)
            if after is not None:
                pending_test = False
                disabled = False
                i = after
                continue
        if kind == "punct" and value in "([{":
            after = group_end(tokens, i)
            if after is not None:
                pending_test = False
                disabled = False
                i = after
                continue
        if kind != "punct" or value != ";":
            pending_test = False
            disabled = False
        i += 1


def test_declarations(path: Path) -> set[str]:
    """Returns the names of the #[test] functions in one Rust test file.

    The source is tokenized, so a #[test] inside a line comment, a nested
    block comment, a string literal or a macro token tree is not a
    declaration. Only a fn in item scope counts: the walk descends into mod
    blocks and skips every function body, so a test written inside another
    function or a trait body is not a declaration. A test disabled by a cfg
    that is always false does not compile and is not declared; a target
    predicate such as cfg(unix) is unknown and keeps the declaration

    """
    tokens = rust_tokens(path.read_text(encoding="utf-8"))
    names: set[str] = set()
    declared_tests_in(tokens, 0, len(tokens), names)
    return names


def decode_m1_text(raw: str) -> str:
    """Decodes the M1 string escapes strictly.

    Only \\n, \\t, \\r, \\0, \\\\ and \\" are accepted; any other escape raises
    ValueError instead of silently dropping the backslash, so a guide value
    cannot compare equal to different bytes.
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
        result.append(bare_string(arg))
    return result


def closure_opens(tokens: list[tuple[str, str]], index: int) -> bool:
    """Whether the `|` at index opens a closure rather than standing for OR
    or a `match` arm pattern."""
    if index == 0:
        return True
    kind, value = tokens[index - 1]
    if kind == "punct":
        if value == "," and match_arm_prefix(tokens, index - 1):
            return False
        return value in "([{,=;!&+-*/%<>:"
    if kind == "ident":
        if value in ("return", "let", "move", "in", "async", "break"):
            return True
        # A loop label sits between `break` and the closure as a `'`
        # token followed by the label ident. A bare ident
        # after `break` is an operand of `||`, not a label.
        if (
            index >= 3
            and tokens[index - 2] == ("punct", "'")
            and tokens[index - 3] == ("ident", "break")
        ):
            return True
    return False


def match_arm_prefix(tokens: list[tuple[str, str]], comma: int) -> bool:
    """Whether the `,` at comma ends a previous arm inside a `match` block."""
    depth = 0
    index = comma - 1
    while index >= 0:
        kind, value = tokens[index]
        if kind == "punct" and value in ")]}":
            depth += 1
        elif kind == "punct" and value in "([{":
            if depth == 0:
                return value == "{"
            depth -= 1
        elif depth == 0 and kind == "punct" and value == ">":
            if index >= 1 and tokens[index - 1] == ("punct", "="):
                return True
        index -= 1
    return False


def closure_end(tokens: list[tuple[str, str]], bar: int) -> int | None:
    """Index just past the closure whose pipes open at bar, or None."""
    if bar >= len(tokens) or tokens[bar] != ("punct", "|") or not closure_opens(tokens, bar):
        return None
    index = bar + 1
    if index < len(tokens) and tokens[index] == ("punct", "|"):
        index += 1
    else:
        depth = 0
        while index < len(tokens):
            kind, value = tokens[index]
            if kind == "punct" and value in "([":
                depth += 1
            elif kind == "punct" and value in ")]":
                depth = max(0, depth - 1)
            elif kind == "punct" and value == "=" and depth == 0 and index + 1 < len(tokens) and tokens[index + 1] == ("punct", ">"):
                return None
            elif kind == "punct" and value == "|" and depth == 0:
                break
            index += 1
        if index >= len(tokens) or tokens[index] != ("punct", "|"):
            return None
        index += 1
    if index + 1 < len(tokens) and tokens[index] == ("punct", "-") and tokens[index + 1] == ("punct", ">"):
        index += 2
        while index < len(tokens) and tokens[index] not in (("punct", "{"), ("punct", "|")):
            index += 1
    if index < len(tokens) and tokens[index] == ("punct", "{"):
        return group_end(tokens, index)
    depth = 0
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value in "([{":
            depth += 1
        elif kind == "punct" and value in ")]}":
            if depth == 0:
                return index
            depth -= 1
        elif (
            kind == "punct"
            and value == "="
            and depth == 0
            and index + 1 < len(tokens)
            and tokens[index + 1] == ("punct", ">")
        ):
            # `=>` at the closure body's depth means the leading bar was a
            # match-arm pattern, not a closure.
            return None
        elif kind == "punct" and value in ",;" and depth == 0:
            return index + 1
        index += 1
    return index


def block_tail(body: list[tuple[str, str]]) -> list[tuple[str, str]] | None:
    """Returns the tail expression of a block body, or None when it ends in a statement."""
    index = 0
    tail_start = 0
    while index < len(body):
        kind, value = body[index]
        if kind == "punct" and value in "([":
            after = group_end(body, index)
            if after is None:
                return None
            index = after
            continue
        if kind == "punct" and value == "{":
            after = group_end(body, index)
            if after is None:
                return None
            # A block that stands at the tail position is the tail itself
            # (`{ { "x" } }`); a block followed by more tokens is a
            # statement.
            if index == tail_start and after == len(body):
                return body[index:]
            if index == tail_start:
                tail_start = after
            index = after
            continue
        if kind == "ident" and value == "fn":
            body_kind, open_at = item_body(body, index + 2)
            if body_kind == "brace" and open_at is not None:
                after = group_end(body, open_at)
                if after is None:
                    return None
                tail_start = after
                index = after
                continue
            if body_kind == "unsupported":
                return None
        if kind == "ident":
            after = skip_macro_tree(body, index)
            if after is not None:
                # A macro call with a semicolon is a statement; one at the
                # tail position is an expression whose value the block
                # returns.
                if value == "macro_rules":
                    tail_start = after
                    index = after
                    continue
                if after < len(body) and body[after] == ("punct", ";"):
                    tail_start = after + 1
                    index = after + 1
                    continue
                if index == tail_start and after == len(body):
                    return body[index:]
                if index == tail_start:
                    tail_start = after
                index = after
                continue
        if kind == "ident" and value in ("if", "while", "loop", "match", "for", "unsafe"):
            after = _block_statement_end(body, index)
            if after is None:
                return None
            if index == tail_start and after == len(body):
                return body[index:]
            if index == tail_start:
                tail_start = after
            index = after
            continue
        if kind == "punct" and value == ";":
            tail_start = index + 1
        index += 1
    tail = body[tail_start:]
    return tail if tail else None


def bare_string(argument: list[tuple[str, str]]) -> tuple[str, str] | None:
    """Returns the string token an argument evaluates to, or None.

    Redundant parentheses are transparent, and a block argument contributes
    only its tail expression: a `let` binding, a discarded inner block or a
    nested fn item is not the value the call receives.
    """
    if not argument:
        return None
    slice_ = argument
    while True:
        if len(slice_) >= 2 and slice_[0] == ("punct", "(") and slice_[-1] == ("punct", ")") and group_end(slice_, 0) == len(slice_):
            slice_ = slice_[1:-1]
            if not slice_:
                return None
            continue
        break
    if len(slice_) >= 2 and slice_[0] == ("punct", "{") and slice_[-1] == ("punct", "}") and group_end(slice_, 0) == len(slice_):
        tail = block_tail(slice_[1:-1])
        if tail is None:
            return None
        return bare_string(tail)
    if len(slice_) == 1 and slice_[0][0] in ("str", "rawstr"):
        return slice_[0]
    return None


def _for_in_end(tokens: list[tuple[str, str]], start: int, end: int) -> int | None:
    """Index just past the top-level `in` of a `for` header, or None.

    A `for` pattern may itself contain braces (`for Run { .. } in [D]`), so
    the iterator starts only after `in`.
    """
    depth = 0
    i = start
    while i < end:
        tok = tokens[i]
        if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
            depth += 1
        elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
            depth -= 1
        elif tok == ("ident", "in") and depth == 0:
            return i + 1
        i += 1
    return None


def _expression_body_brace(
    tokens: list[tuple[str, str]], start: int, end: int
) -> int | None:
    """Index of the body's opening brace after a header expression, or None.

    The header is parsed as a token-level expression: a brace group is a
    block value when no value is pending and the body once a value exists;
    nested `if`/`while`/`for`/`match`/`loop` controls, `if let` patterns,
    turbofish generics and all operator tokens are consumed as part of the
    header.
    """

    def skip_generic(i: int) -> int | None:
        depth = 0
        while i < end:
            kind, value = tokens[i]
            if kind == "punct" and value == "<":
                depth += 1
            elif kind == "punct" and value == ">":
                # `->` inside a generic argument (`None::<fn() -> bool>`)
                # is an arrow, not the close of the list.
                if depth > 0 and i > 0 and tokens[i - 1] == ("punct", "-"):
                    i += 1
                    continue
                depth -= 1
                if depth == 0:
                    return i + 1
            elif kind == "punct" and value in "([{":
                after = group_end(tokens, i)
                if after is None:
                    return None
                i = after
                continue
            i += 1
        return None

    def skip_angle(open_at: int) -> int | None:
        depth = 0
        i = open_at
        while i < end:
            kind, value = tokens[i]
            if kind == "punct" and value == "<":
                depth += 1
            elif kind == "punct" and value == ">":
                if depth > 0 and i > 0 and tokens[i - 1] == ("punct", "-"):
                    i += 1
                    continue
                depth -= 1
                if depth == 0:
                    return i + 1
            elif kind == "punct" and value in "([{":
                after = group_end(tokens, i)
                if after is None:
                    return None
                i = after
                continue
            i += 1
        return None

    def control(i: int) -> int | None:
        keyword = tokens[i][1]
        j = i + 1
        if keyword in ("loop", "unsafe"):
            if j < end and tokens[j] == ("punct", "{"):
                return group_end(tokens, j)
            return None
        if keyword == "for":
            after_in = _for_in_end(tokens, j, end)
            if after_in is None:
                return None
            j = after_in
        if keyword in ("if", "while") and j < end and tokens[j] == ("ident", "let"):
            j += 1
            depth = 0
            while j < end:
                tok = tokens[j]
                if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                    depth += 1
                elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                    depth -= 1
                elif tok == ("punct", "=") and depth == 0:
                    break
                j += 1
            if j >= end:
                return None
            j += 1
        body = _expression_body_brace(tokens, j, end)
        if body is None:
            return None
        after = group_end(tokens, body)
        if after is None:
            return None
        if keyword in ("if", "while"):
            while after < end and tokens[after] == ("ident", "else"):
                nxt = after + 1
                if nxt < end and tokens[nxt] == ("ident", "if"):
                    after = control(nxt)
                    if after is None:
                        return None
                    continue
                if nxt < end and tokens[nxt] == ("punct", "{"):
                    after = group_end(tokens, nxt)
                    if after is None:
                        return None
                    continue
                return None
        return after

    i = start
    have_value = False
    while i < end:
        kind, value = tokens[i]
        if kind == "ident" and value == "let" and not have_value:
            j = i + 1
            depth = 0
            while j < end:
                tok = tokens[j]
                if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                    depth += 1
                elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                    depth -= 1
                elif tok == ("punct", "=") and depth == 0:
                    break
                j += 1
            if j >= end:
                return None
            i = j + 1
            have_value = False
            continue
        if (
            kind == "ident"
            and value in ("if", "while", "for", "match", "loop", "unsafe")
            and not have_value
        ):
            after = control(i)
            if after is None:
                return None
            i = after
            have_value = True
            continue
        if kind == "ident" and value in ("const", "async") and not have_value:
            # `const { ... }` and `async { ... }` are block values inside the
            # header, not the statement body.
            j = i + 1
            if value == "async" and j < end and tokens[j] == ("ident", "move"):
                j += 1
            if j >= end or tokens[j] != ("punct", "{"):
                return None
            after = group_end(tokens, j)
            if after is None:
                return None
            i = after
            have_value = True
            continue
        if kind == "punct" and value == "{":
            if have_value:
                return i
            after = group_end(tokens, i)
            if after is None:
                return None
            i = after
            have_value = True
            continue
        if kind == "punct" and value in "([":
            after = group_end(tokens, i)
            if after is None:
                return None
            i = after
            have_value = True
            continue
        if kind == "punct" and value in ")]};,":
            return None
        if kind == "punct" and value == "'":
            # A loop label or labeled block prefix (`'x: { ... }`,
            # `'x: loop { ... }`): the label is not a value; the construct
            # after it supplies the value.
            if (
                i + 2 < end
                and tokens[i + 1][0] in ("ident", "rawident")
                and tokens[i + 2] == ("punct", ":")
            ):
                i += 3
                have_value = False
                continue
            i += 1
            continue
        if (
            kind == "punct"
            and value == "<"
            and not have_value
        ):
            # `<Ty as Trait>::Item` / `<Option<bool>>::None` starts a
            # qualified path, not a comparison.
            after = skip_angle(i)
            if (
                after is not None
                and after + 1 < end
                and tokens[after] == ("punct", ":")
                and tokens[after + 1] == ("punct", ":")
            ):
                i = after + 2
                if i < end and tokens[i][0] in ("ident", "rawident"):
                    i += 1
                    have_value = True
                    continue
                return None
        if (
            kind == "punct"
            and value == "."
            and i + 1 < end
            and tokens[i + 1] == ("punct", ".")
        ):
            # `..` / `..=` is a complete range value, so `for i in 0.. {}`
            # has an iterator expression before the body brace.
            i += 2
            if i < end and tokens[i] == ("punct", "="):
                i += 1
            have_value = True
            continue
        if kind == "punct" and value == ":" and i + 1 < end and tokens[i + 1] == ("punct", ":"):
            j = i + 2
            if j < end and tokens[j] == ("punct", "<"):
                after = skip_generic(j)
                if after is None:
                    return None
                i = after
                have_value = True
                continue
            if j < end and tokens[j][0] in ("ident", "rawident"):
                i = j + 1
                have_value = True
            else:
                i += 1
            continue
        if kind == "punct" and value in "=!<>+-*/%^&|.":
            have_value = False
            i += 1
            continue
        if kind == "ident" and value == "in":
            have_value = False
            i += 1
            continue
        if kind == "ident" and value == "else":
            return None
        if kind in ("ident", "rawident", "str", "rawstr", "other"):
            have_value = True
            i += 1
            continue
        i += 1
    return None


def _block_statement_end(tokens: list[tuple[str, str]], cursor: int) -> int | None:
    """Index just past a block-ended statement starting at cursor, or None.

    A conditional's header may itself contain a block (`if { true } { ... }`,
    `match { Some(D) } { ... }`, `for run in { [D] } { ... }`): a `{ ... }`
    group followed directly by another `{ ... }` is part of the header, and
    the last group is the body. An `else` chain is consumed whole

    """
    n = len(tokens)
    if cursor >= n or tokens[cursor][0] != "ident":
        return None
    keyword = tokens[cursor][1]
    if keyword not in ("if", "while", "loop", "match", "for", "unsafe"):
        return None
    index = cursor + 1
    # An optional loop label: `'label: loop { ... }`.
    if index + 2 < n and tokens[index] == ("punct", "'") and tokens[index + 2] == ("punct", ":"):
        index += 3
    if keyword == "loop" or keyword == "unsafe":
        if index < n and tokens[index] == ("punct", "{"):
            return group_end(tokens, index)
        return None
    if keyword == "for":
        after_in = _for_in_end(tokens, index, n)
        if after_in is None:
            return None
        index = after_in

    body = _expression_body_brace(tokens, index, n)
    if body is None:
        return None
    after_body = group_end(tokens, body)
    if after_body is None:
        return None
    if keyword in ("if", "while"):
        # Consume any `else` / `else if` chain.
        while after_body < n and tokens[after_body] == ("ident", "else"):
            nxt = after_body + 1
            if nxt < n and tokens[nxt] == ("ident", "if"):
                nested = _block_statement_end(tokens, nxt)
                if nested is None:
                    return None
                after_body = nested
                continue
            if nxt < n and tokens[nxt] == ("punct", "{"):
                after = group_end(tokens, nxt)
                if after is None:
                    return None
                after_body = after
                continue
            return None
    return after_body


def disabled_statement_end(tokens: list[tuple[str, str]], index: int) -> int | None:
    """If a disabled `#[cfg(...)]` attribute starts at index, return the index
    just past the statement or block it applies to; otherwise None.

    `#[cfg(any())] { ... }` and `#[cfg(any())] let x = ...;` never compile, so
    their tokens are not evidence. A run of attributes before
    one statement is skipped together, and a block-ended statement is consumed
    whole.
    """
    if index >= len(tokens) or tokens[index] != ("punct", "#"):
        return None
    if index + 1 >= len(tokens) or tokens[index + 1] != ("punct", "["):
        return None
    close = group_end(tokens, index + 1)
    if close is None:
        return None
    attr = tokens[index + 2 : close - 1]
    if not attribute_is_disabled(attr):
        return None
    cursor = close
    # Skip any further attributes attached to the same statement.
    while cursor + 1 < len(tokens) and tokens[cursor] == ("punct", "#") and tokens[cursor + 1] == ("punct", "["):
        nxt = group_end(tokens, cursor + 1)
        if nxt is None:
            return None
        cursor = nxt
    if cursor < len(tokens) and tokens[cursor] == ("punct", "{"):
        return group_end(tokens, cursor)
    block_end = _block_statement_end(tokens, cursor)
    if block_end is not None:
        return block_end
    if cursor < len(tokens) and tokens[cursor][0] == "ident" and tokens[cursor][1] in (
        "if", "while", "loop", "match", "for", "unsafe"
    ):
        # The boundary could not be resolved: withhold the rest as evidence
        # rather than swallowing a live statement or exposing disabled code.
        return len(tokens)
    depth = 0
    while cursor < len(tokens):
        kind, value = tokens[cursor]
        if kind == "punct" and value in "([{":
            depth += 1
        elif kind == "punct" and value in ")]}":
            if depth == 0:
                return cursor
            depth -= 1
        elif kind == "punct" and value == ";" and depth == 0:
            return cursor + 1
        cursor += 1
    return cursor


def loads_fixture(tokens: list[tuple[str, str]], fixture: str) -> bool:
    """Whether a fixture-loading helper is called with fixture in tokens.

    Nested fn items, closures, async bodies, `if false` bodies and macro
    token trees are skipped: a loader written there is not evaluated when
    the test runs, so it is not a load (
    ). The name argument is resolved through
    redundant parentheses and a block tail, and only the helper's own name
    slot counts. A loader call whose name slot is not a whole literal makes
    the whole body untrusted: no row can rely on a partial scan, matching
    the Rust traceability check.
    """
    matched, unsupported = loader_status(tokens)
    return fixture in matched and not unsupported


def deferred_block_end(tokens: list[tuple[str, str]], index: int) -> int | None:
    """Index just past an `async` or `if false` block that does not run."""
    if index >= len(tokens) or tokens[index][0] != "ident":
        return None
    value = tokens[index][1]
    cursor = index + 1
    if value == "async":
        if cursor < len(tokens) and tokens[cursor] == ("ident", "move"):
            cursor += 1
        if cursor < len(tokens) and tokens[cursor] == ("punct", "{"):
            return group_end(tokens, cursor)
        return None
    if value == "if":
        # `if false { ... }` and redundant parentheses around the literal.
        while cursor < len(tokens) and tokens[cursor] == ("punct", "("):
            after = group_end(tokens, cursor)
            if after is None:
                return None
            if after == cursor + 2 and tokens[cursor + 1] == ("punct", ")"):
                return None
            cursor += 1
        if cursor < len(tokens) and tokens[cursor] == ("ident", "false"):
            cursor += 1
            # close the redundant parentheses opened around `false`
            while cursor < len(tokens) and tokens[cursor] == ("punct", ")"):
                cursor += 1
            if cursor < len(tokens) and tokens[cursor] == ("punct", "{"):
                return group_end(tokens, cursor)
    return None


def assert_call_arguments(
    tokens: list[tuple[str, str]], call: int
) -> list[list[tuple[str, str]]] | None:
    """Splits the call at call into its top-level argument token slices."""
    if call + 1 >= len(tokens) or tokens[call + 1] != ("punct", "("):
        return None
    close = group_end(tokens, call + 1)
    if close is None:
        return None
    inner = tokens[call + 2 : close - 1]
    args: list[list[tuple[str, str]]] = []
    current: list[tuple[str, str]] = []
    index = 0
    while index < len(inner):
        kind, value = inner[index]
        if kind == "punct" and value in "([{":
            after = group_end(inner, index)
            if after is None:
                return None
            current.extend(inner[index:after])
            index = after
            continue
        if kind == "punct" and value == ",":
            args.append(current)
            current = []
            index += 1
            continue
        current.append((kind, value))
        index += 1
    # rustfmt writes a trailing comma in a multiline call; the empty last
    # slice after it is not an argument.
    if current or not args:
        args.append(current)
    return args


def pattern_binding_names(tokens: list[tuple[str, str]], start: int) -> list[str]:
    """Names a `let` pattern introduces before its `=`.

    Only identifiers in binding position count: a path segment before `::`,
    a type/variant name before `(` or `{`, a field label before a single `:`
    and the wildcard `_` are not bindings; `ref` and `mut` are modifiers. A
    raw identifier `r#name` binds the plain name `name`.
    """
    names: list[str] = []
    depth = 0
    index = start
    keywords = {
        "mut", "ref", "Some", "None", "Ok", "Err", "true", "false",
        "self", "Self", "super", "crate",
    }
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value in "([{":
            depth += 1
            index += 1
            continue
        if kind == "punct" and value in ")]}":
            if depth == 0:
                break
            depth -= 1
            index += 1
            continue
        if kind == "punct" and value == "=" and depth == 0:
            break
        if kind in ("ident", "rawident") and value not in keywords:
            prev = tokens[index - 1] if index > start else None
            nxt = tokens[index + 1] if index + 1 < len(tokens) else None
            is_path = prev == ("punct", ":") and index - 2 >= start and tokens[index - 2] == ("punct", ":")
            is_field = nxt == ("punct", ":") and (index + 2 >= len(tokens) or tokens[index + 2] != ("punct", ":"))
            is_ctor = nxt in (("punct", "("), ("punct", "{"))
            is_type_path = nxt == ("punct", ":") and index + 2 < len(tokens) and tokens[index + 2] == ("punct", ":")
            if not (is_path or is_field or is_ctor or is_type_path) and value != "_":
                # The tokenizer already stores a raw identifier by its logical
                # name without `r#`, so both kinds contribute `value` directly
                # (compound pattern `Some(r#run)`).
                names.append(value)
        index += 1
    return names


def statement_end(tokens: list[tuple[str, str]], start: int) -> int:
    """Index just past the `;` ending the statement that starts at start."""
    depth = 0
    index = start
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "punct" and value in "([{":
            depth += 1
        elif kind == "punct" and value in ")]}":
            if depth == 0:
                return index
            depth -= 1
        elif kind == "punct" and value == ";" and depth == 0:
            return index + 1
        index += 1
    return index


def loader_status(tokens: list[tuple[str, str]]) -> tuple[set[str], bool]:
    """Returns (fixtures loaded, unsupported) for a test body.

    A loader call whose name slot is not a whole literal makes the whole body
    untrusted: no row can rely on a partial scan, matching the Rust
    traceability check.
    """
    matched: set[str] = set()
    unsupported = False
    index = 0
    while index < len(tokens):
        kind, value = tokens[index]
        if kind == "ident" and value == "fn":
            # Only `fn NAME` starts an item; `fn(...)` is a function-pointer
            # type inside an annotation, so the initializer after it is still
            # scanned.
            if index + 1 < len(tokens) and tokens[index + 1][0] == "ident":
                body_kind, open_at = item_body(tokens, index + 2)
                if body_kind == "brace" and open_at is not None:
                    after = group_end(tokens, open_at)
                    if after is None:
                        return matched, True
                    index = after
                    continue
                if body_kind == "unsupported":
                    return matched, True
        if kind == "punct" and value == "#":
            after = disabled_statement_end(tokens, index)
            if after is not None:
                index = after
                continue
        if kind == "ident" and deferred_block_end(tokens, index) is not None:
            index = deferred_block_end(tokens, index)
            continue
        if kind in ("ident", "rawident"):
            after = skip_macro_tree(tokens, index)
            if after is not None:
                index = after
                continue
        if kind == "punct" and value == "|":
            after = closure_end(tokens, index)
            if after is not None:
                index = after
                continue
        if kind in ("ident", "rawident") and value in ("build_and_run_fixture", "copy_fixture", "check_golden"):
            if index + 1 < len(tokens) and tokens[index + 1] == ("punct", "("):
                args = call_string_arguments(tokens, index)
                slot = 0 if value in ("build_and_run_fixture", "check_golden") else 1
                if len(args) <= slot or args[slot] is None:
                    unsupported = True
                else:
                    try:
                        matched.add(decode_literal(args[slot]))
                    except ValueError:
                        unsupported = True
        index += 1
    return matched, unsupported


def asserted_outputs(path: Path, test: str, fixture: str) -> list[str]:
    """Returns the stdout literals a test asserts for a fixture's own run.

    The test body is tokenized and scanned with Rust's lexical scopes: a
    block gets a fresh scope, a `let` binding is installed in the current
    scope only after its initializer has been scanned, and a pattern in an
    `if let`/`while let` header, a `match` arm or a `for` loop shadows the
    same name inside its body. An `assert_ran` or `assert_trapped` on NAME
    counts only while NAME still holds that loader result. Only a whole
    string literal in the stdout slot counts. Nested fn items, closures,
    async bodies and inert macro token trees are skipped. A body with an
    unsupported loader call yields no assertions, matching the Rust
    traceability check.
    """
    tokens = function_body(rust_tokens(path.read_text(encoding="utf-8")), test)
    if tokens is None:
        return []
    matched, unsupported = loader_status(tokens)
    if unsupported or fixture not in matched:
        return []
    results: list[str] = []

    def lookup(scopes: list[dict[str, str | None]], name: str) -> str | None:
        for scope in reversed(scopes):
            if name in scope:
                return scope[name]
        return None

    def loop_pattern_names(start: int, end: int) -> list[str]:
        """Pattern names of a `for` loop, bounded at `in`."""
        depth = 0
        i = start
        while i < end:
            tok = tokens[i]
            if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                depth += 1
            elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                depth -= 1
            elif tok == ("ident", "in") and depth == 0:
                return pattern_binding_names(tokens[start:i], 0)
            i += 1
        return []

    def _assignment_rhs_end(start: int, stop: int) -> int:
        depth = 0
        i = start
        while i < stop:
            kind, value = tokens[i]
            if kind == "punct" and value in "([{":
                depth += 1
            elif kind == "punct" and value in ")]}":
                if depth == 0:
                    return i
                depth -= 1
            elif kind == "punct" and value in ";," and depth == 0:
                return i + 1 if value == ";" else i
            i += 1
        return stop

    def invalidate(scopes: list[dict[str, str | None]], name: str) -> None:
        for scope in reversed(scopes):
            if name in scope:
                scope[name] = None
                return

    place_keywords = {
        "if", "while", "for", "match", "loop", "let", "else", "return",
        "break", "continue", "fn", "struct", "enum", "union", "type", "impl",
        "trait", "pub", "use", "as", "in", "mut", "ref", "move", "unsafe",
        "async", "await", "where", "dyn", "crate", "self", "super", "mod",
        "const", "static", "box",
    }

    def _place_at(
        i: int, stop: int
    ) -> tuple[int, list[str], list[tuple[int, int]]] | None:
        """(index past a pure lvalue place, base names, evaluated components).

        Recognises `name`, `name.field`, an index place `name[..]`, and a
        parenthesised or bracketed destructuring whose every element is
        itself a place (recursively), including trailing field and index
        suffixes after a group like `(run).stdout` or `(run.stdout)[0]`. The
        index subexpressions are returned so the scan can evaluate them in
        order before invalidating the written base (
        ). A call `name(..)` and any non-place element
        (literal, comparison, method chain) is rejected.
        """
        if i >= stop:
            return None
        kind, value = tokens[i]
        if kind == "rawident" or (kind == "ident" and value not in place_keywords):
            names = [value]
            exprs: list[tuple[int, int]] = []
            j = i + 1
            while j < stop:
                if (
                    j + 1 < stop
                    and tokens[j] == ("punct", ".")
                    and tokens[j + 1][0] in ("ident", "rawident", "other")
                ):
                    j += 2
                    continue
                if tokens[j] == ("punct", "["):
                    close = group_end(tokens, j)
                    if close is None or close > stop:
                        return None
                    exprs.append((j + 1, close - 1))
                    j = close
                    continue
                break
            if j < stop and tokens[j] == ("punct", "("):
                return None
            return (j, names, exprs)
        if kind == "punct" and value in "([":
            close = group_end(tokens, i)
            if close is None or close > stop:
                return None
            names = []
            exprs = []
            segs: list[tuple[int, int]] = []
            depth = 0
            cur = i + 1
            p = i + 1
            # `close` is exclusive: the closing bracket sits at close - 1.
            while p < close - 1:
                kk, vv = tokens[p]
                if kk == "punct" and vv in "([{":
                    depth += 1
                elif kk == "punct" and vv in ")]}":
                    if depth == 0:
                        break
                    depth -= 1
                elif kk == "punct" and vv == "," and depth == 0:
                    segs.append((cur, p))
                    cur = p + 1
                p += 1
            segs.append((cur, close - 1))
            nonempty = [(s, e) for (s, e) in segs if s < e]
            if not nonempty:
                return None
            for (s, e) in nonempty:
                if e - s == 2 and tokens[s] == ("punct", ".") and tokens[s + 1] == ("punct", "."):
                    continue
                r = _place_at(s, e)
                if r is None or r[0] != e:
                    return None
                names.extend(r[1])
                exprs.extend(r[2])
            j = close
            while j < stop:
                if (
                    j + 1 < stop
                    and tokens[j] == ("punct", ".")
                    and tokens[j + 1][0] in ("ident", "rawident", "other")
                ):
                    j += 2
                    continue
                if tokens[j] == ("punct", "["):
                    close = group_end(tokens, j)
                    if close is None or close > stop:
                        return None
                    exprs.append((j + 1, close - 1))
                    j = close
                    continue
                break
            return (j, names, exprs)
        return None

    def _let_conjunct_end(s: int, e: int) -> int | None:
        """Index of the top-level `=` that ends a `let` pattern, or None."""
        j = s + 1
        depth = 0
        while j < e:
            tok = tokens[j]
            if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                depth += 1
            elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                depth -= 1
            elif tok == ("punct", "=") and depth == 0:
                return j
            j += 1
        return None

    def _starts_conjunct(i: int, stop: int) -> bool:
        """Whether tokens[i:] begins a fresh conjunct rather than being part
        of the previous one (a reference `&&x` or `&&Some(..)` is not a split)."""
        kind, value = tokens[i]
        if kind == "ident":
            if value == "let":
                return True
            if value in ("true", "false"):
                return True
            return False
        if kind == "str" or kind == "rawstr" or kind == "other":
            return True
        if kind == "punct" and value in "(!-':":
            return True
        if kind == "punct" and value in "([{":
            return True
        if kind == "punct" and value == "&":
            return False
        if kind == "punct" and value == "<":
            return True
        return False

    def scan_condition(
        start: int, stop: int, scopes: list[dict[str, str | None]]
    ) -> bool:
        """Walks a condition left to right; returns whether a scope was pushed.

        Each top-level `&&` conjunction is scanned in order. A `let` conjunct
        scans its initializer with the names bound so far, then installs its
        pattern names for the later conjuncts and the body, which are popped
        by the caller after the body. A `&&` prefix on a
        reference pattern or borrowed initializer is not a conjunction
        separator.
        """
        segs: list[tuple[int, int]] = []
        depth = 0
        seg_start = start
        i = start
        while i < stop:
            kind, value = tokens[i]
            if kind == "punct" and value in "([{":
                depth += 1
            elif kind == "punct" and value in ")]}":
                depth -= 1
            elif (
                depth == 0
                and kind == "punct"
                and value == "&"
                and i + 1 < stop
                and tokens[i + 1] == ("punct", "&")
            ):
                # `&&` splits only when a complete expression precedes it and
                # the following token can start another operand. Leading or
                # borrowed `&&` prefixes belong to their expression.
                if i > seg_start and _starts_conjunct(i + 2, stop):
                    segs.append((seg_start, i))
                    i += 2
                    seg_start = i
                    continue
                i += 1
                continue
            i += 1
        segs.append((seg_start, stop))
        pushed = False
        for (s, e) in segs:
            if s >= e:
                continue
            if tokens[s] == ("ident", "let"):
                j = _let_conjunct_end(s, e)
                if j is not None:
                    scan(j + 1, e, scopes)
                    if not pushed:
                        scopes.append({})
                        pushed = True
                    for name in pattern_binding_names(tokens[s + 1 : j], 0):
                        scopes[-1][name] = None
                    continue
            scan(s, e, scopes)
        return pushed

    def scan(start: int, end: int, scopes: list[dict[str, str | None]]) -> None:
        i = start
        while i < end:
            kind, value = tokens[i]
            if kind == "ident" and value == "fn":
                if i + 1 < len(tokens) and tokens[i + 1][0] == "ident":
                    body_kind, open_at = item_body(tokens, i + 2)
                    if body_kind == "brace" and open_at is not None:
                        after = group_end(tokens, open_at)
                        if after is None:
                            return
                        i = after
                        continue
                    if body_kind == "unsupported":
                        return
            if kind in ("ident", "rawident"):
                after = skip_macro_tree(tokens, i)
                if after is not None:
                    i = after
                    continue
                after = deferred_block_end(tokens, i)
                if after is not None:
                    i = after
                    continue
            if kind == "punct" and value == "|":
                after = closure_end(tokens, i)
                if after is not None:
                    i = after
                    continue
            if kind == "punct" and value == "#":
                after = disabled_statement_end(tokens, i)
                if after is not None:
                    i = after
                    continue
            if kind == "punct" and value == "{":
                after = group_end(tokens, i)
                if after is None:
                    return
                scopes.append({})
                scan(i + 1, after - 1, scopes)
                scopes.pop()
                i = after
                continue
            if kind == "ident" and value in ("if", "while"):
                # `if`/`while` with an optional `let` chain: every top-level
                # conjunction is scanned in order, each `let` binding its
                # pattern only for the later conjuncts and the body, never
                # for its own initializer or an earlier conjunct.
                k = _expression_body_brace(tokens, i + 1, end)
                if k is not None:
                    after = group_end(tokens, k)
                    if after is None:
                        return
                    pushed = scan_condition(i + 1, k, scopes)
                    if not pushed:
                        # A plain `if`/`while` body gets its own scope so a
                        # `let` inside it does not leak to the enclosing block
                        # (the same scope a standalone `{ ... }` gets).
                        scopes.append({})
                    scan(k + 1, after - 1, scopes)
                    scopes.pop()
                    i = after
                    continue
                i += 1
                continue
            if kind == "ident" and value == "let":
                cursor = i + 1
                if cursor < end and tokens[cursor] == ("ident", "mut"):
                    cursor += 1
                simple = (
                    cursor + 1 < end
                    and tokens[cursor][0] in ("ident", "rawident")
                    and tokens[cursor + 1] in (("punct", "="), ("punct", ":"))
                )
                if not simple:
                    # A pattern binding: find the `=` at depth 0, scan the
                    # initializer first, then bind the pattern names in the
                    # current scope.
                    j = cursor
                    depth = 0
                    while j < end:
                        tok = tokens[j]
                        if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                            depth += 1
                        elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                            depth -= 1
                        elif tok == ("punct", "=") and depth == 0:
                            break
                        j += 1
                    if j < end and tokens[j] == ("punct", "="):
                        init_end = min(statement_end(tokens, j + 1), end)
                        scan(j + 1, init_end, scopes)
                        for name in pattern_binding_names(tokens, cursor):
                            scopes[-1][name] = None
                        i = init_end
                        continue
                if cursor < end and tokens[cursor][0] in ("ident", "rawident"):
                    var = tokens[cursor][1]
                    annotated = False
                    probe = cursor + 1
                    if probe < end and tokens[probe] == ("punct", ":"):
                        type_start = probe + 1
                        probe += 1
                        while probe < end and tokens[probe] not in (("punct", "="), ("punct", ";")):
                            probe += 1
                        type_tokens = tokens[type_start:probe]
                        annotated = not (
                            len(type_tokens) == 1 and type_tokens[0] == ("ident", "Run")
                        )
                    if probe < end and tokens[probe] == ("punct", ";"):
                        # A typed declaration without an initializer shadows
                        # the name from here.
                        scopes[-1][var] = None
                        i = probe + 1
                        continue
                    if probe < end and tokens[probe] == ("punct", "="):
                        bound: str | None = None
                        rhs = probe + 1
                        init_end = min(statement_end(tokens, rhs), end)
                        if (
                            not annotated
                            and rhs < end
                            and tokens[rhs][0] in ("ident", "rawident")
                            and tokens[rhs][1] in ("build_and_run_fixture", "copy_fixture")
                            and rhs + 1 < end
                            and tokens[rhs + 1] == ("punct", "(")
                        ):
                            call_end = group_end(tokens, rhs + 1)
                            loader_args = (
                                assert_call_arguments(tokens, rhs) if call_end is not None else None
                            )
                            slot = 0 if tokens[rhs][1] == "build_and_run_fixture" else 1
                            # The loader call must be the whole initializer; a
                            # chained call uses its result only as a boolean or
                            # intermediate value.
                            whole = call_end is not None and (
                                call_end == init_end
                                or (
                                    call_end + 1 == init_end
                                    and tokens[call_end] == ("punct", ";")
                                )
                            )
                            if whole and loader_args is not None and len(loader_args) > slot:
                                literal = bare_string(loader_args[slot])
                                if literal is not None:
                                    try:
                                        bound = decode_literal(literal)
                                    except ValueError:
                                        bound = None
                        scan(rhs, init_end, scopes)
                        scopes[-1][var] = bound
                        i = init_end
                        continue
            if kind == "ident" and value in ("match", "for"):
                header_start = i + 1
                if value == "for":
                    after_in = _for_in_end(tokens, i + 1, end)
                    if after_in is None:
                        i += 1
                        continue
                    header_start = after_in
                body = _expression_body_brace(tokens, header_start, end)
                if body is not None:
                    after = group_end(tokens, body)
                    if after is None:
                        return
                    if value == "for":
                        # The pattern binds only inside the body; the iterator
                        # expression runs with the outer bindings.
                        scan(header_start, body, scopes)
                        names = loop_pattern_names(i + 1, header_start)
                        scopes.append({name: None for name in names})
                        scan(body + 1, after - 1, scopes)
                        scopes.pop()
                    else:
                        # The scrutinee runs with the outer bindings; each arm
                        # gets its own pattern scope.
                        scan(i + 1, body, scopes)
                        arm = body + 1
                        body_end = after - 1
                        while arm < body_end:
                            k = arm
                            depth = 0
                            while k < body_end:
                                tok = tokens[k]
                                if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                                    depth += 1
                                elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                                    depth -= 1
                                elif (
                                    tok == ("punct", "=")
                                    and k + 1 < body_end
                                    and tokens[k + 1] == ("punct", ">")
                                    and depth == 0
                                ):
                                    break
                                k += 1
                            if k >= body_end:
                                break
                            pat_start = arm
                            while pat_start < k and tokens[pat_start] == ("punct", "|"):
                                pat_start += 1
                            # A guard `if COND` reads the outer scope: only the
                            # pattern before it binds names.
                            pat_end = k
                            depth = 0
                            g = pat_start
                            while g < k:
                                tok = tokens[g]
                                if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                                    depth += 1
                                elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                                    depth -= 1
                                elif tok == ("ident", "if") and depth == 0:
                                    pat_end = g
                                    break
                                g += 1
                            names = (
                                pattern_binding_names(tokens[pat_start:pat_end], 0)
                                if pat_end > pat_start
                                else []
                            )
                            guard_start = pat_end
                            if guard_start < k and tokens[guard_start] == ("ident", "if"):
                                guard_start += 1
                            guard_end = k
                            b = k + 2
                            if b < body_end and tokens[b] == ("punct", "{"):
                                arm_after = group_end(tokens, b)
                                if arm_after is None:
                                    return
                            else:
                                j = b
                                depth = 0
                                while j < body_end:
                                    tok = tokens[j]
                                    if tok in (("punct", "("), ("punct", "["), ("punct", "{")):
                                        depth += 1
                                    elif tok in (("punct", ")"), ("punct", "]"), ("punct", "}")):
                                        depth -= 1
                                    elif tok == ("punct", ",") and depth == 0:
                                        break
                                    j += 1
                                arm_after = j
                            scopes.append({name: None for name in names})
                            if guard_start < guard_end:
                                scan(guard_start, guard_end, scopes)
                            scan(b, min(arm_after, body_end), scopes)
                            scopes.pop()
                            arm = arm_after + 1 if arm_after < body_end and tokens[arm_after] == ("punct", ",") else arm_after
                            if arm <= k:
                                arm = k + 2
                    i = after
                    continue
                i += 1
                continue
            if kind in ("ident", "rawident") and value in ("assert_ran", "assert_trapped"):
                parsed = parse_assert(tokens, i, with_status=(value == "assert_ran"))
                if parsed is not None:
                    var, literal = parsed
                    if lookup(scopes, var) == fixture and literal is not None:
                        results.append(decode_literal(literal))
                i += 1
                continue
            if kind == "rawident" or (kind == "ident" and value not in place_keywords) or (
                kind == "punct" and value in "(["
            ):
                # An assignment whose target is a place: a plain `x = ...`, a
                # result-field write `run.stdout = ...`, an index write
                # `vec[i] = ...`, or a destructuring `(run.stdout,) = ...`,
                # `((run,),) = ...`, `(run).stdout = ...`. The right side is
                # scanned first so an old-value read keeps its credit, then the
                # base names are invalidated; a parenthesised comparison
                # `(run.status) == 0` is not an assignment.
                place = _place_at(i, end)
                if place is not None:
                    past, tnames, texprs = place
                    if (
                        past < end
                        and tokens[past] == ("punct", "=")
                        and not (past + 1 < end and tokens[past + 1] in (("punct", "="), ("punct", ">")))
                        and not (i > 0 and tokens[i - 1] == ("ident", "fn"))
                    ):
                        rhs_end = _assignment_rhs_end(past + 1, end)
                        scan(past + 1, rhs_end, scopes)
                        for (s, e) in texprs:
                            scan(s, e, scopes)
                        for name in tnames:
                            invalidate(scopes, name)
                        i = rhs_end
                        continue
            i += 1

    scan(0, len(tokens), [{}])
    return results


def parse_assert(
    tokens: list[tuple[str, str]], call: int, with_status: bool
) -> tuple[str, tuple[str, str] | None] | None:
    """Parses assert_ran(&var, status, "stdout") or assert_trapped(&var, "out").

    The stdout slot must be one whole string literal (after redundant
    parentheses); a literal that is part of a larger expression is not the
    asserted bytes.
    """
    args = assert_call_arguments(tokens, call)
    if args is None:
        return None
    # Both helpers take three arguments: the run, the stdout slot and one
    # more (the exit status for assert_ran, the trap text for
    # assert_trapped).
    if len(args) != 3:
        return None
    var_arg = args[0]
    cursor = 0
    if cursor < len(var_arg) and var_arg[cursor] == ("punct", "&"):
        cursor += 1
    if cursor + 1 != len(var_arg) or var_arg[cursor][0] not in ("ident", "rawident"):
        return None
    var = var_arg[cursor][1]
    # assert_ran(&run, status, stdout): the stdout slot is last;
    # assert_trapped(&run, stdout, trap): it is the middle argument.
    stdout_slot = args[2] if with_status else args[1]
    literal = bare_string(stdout_slot)
    if literal is None:
        # A slot that is not a whole literal cannot be credited; report a
        # marker so the caller treats the assertion as unsupported rather
        # than silently ignoring a value that may match.
        return var, None
    return var, literal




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

# Embedded Python heredocs in workflow steps must compile. A broken script
# would only fail when its step runs on a runner, so check the syntax here.
# The check reads the parsed workflow, so it runs only when PyYAML loaded;
# the YAML pass above has already reported a missing module or bad syntax.
HEREDOC = re.compile(r"<<'(?P<tag>[A-Za-z_][A-Za-z0-9_]*)'\n(?P<body>.*?)\n(?P=tag)(?:\n|$)", re.S)
if yaml is not None:
    for path in sorted((ROOT / ".github" / "workflows").glob("*.y*ml")):
        rel = path.relative_to(ROOT).as_posix()
        try:
            workflow = yaml.safe_load(path.read_text(encoding="utf-8"))
        except yaml.YAMLError:
            continue
        if not isinstance(workflow, dict):
            continue
        for job_name, job in (workflow.get("jobs") or {}).items():
            if not isinstance(job, dict):
                continue
            for step in job.get("steps") or []:
                if not isinstance(step, dict):
                    continue
                run = step.get("run")
                if not isinstance(run, str):
                    continue
                for match in HEREDOC.finditer(run):
                    tag = match.group("tag")
                    body = match.group("body")
                    if tag == "PY":
                        try:
                            compile(body, f"{rel}:{job_name}:{step.get('name', 'step')}", "exec")
                        except SyntaxError as exc:
                            fail(f"{rel}: embedded Python in {step.get('name', 'step')} does not compile: {exc}")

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

# Scan self-check: the parser helpers above are shared by the guide check,
# and silent drift in them would let a wrong row pass. These fixtures are
# the same shapes the Rust traceability tests pin; a
# change to one side must keep both tables agreeing.

def self_test() -> None:
    def load_ok(source: str, owner: str, fixture: str) -> bool:
        body = function_body(rust_tokens(source), owner)
        return body is not None and loads_fixture(body, fixture)

    cases = [
        (
            '#[test]\nfn owner() { let _never = async { build_and_run_fixture("arith.rf"); }; build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "hello.rf",
            True,
            "real load outside async",
        ),
        (
            '#[test]\nfn owner() { let _never = async { build_and_run_fixture("arith.rf"); }; build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "arith.rf",
            False,
            "async body is not evidence",
        ),
        (
            '#[test]\nfn owner() { if false { build_and_run_fixture("arith.rf"); } build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "hello.rf",
            True,
            "real load after if false",
        ),
        (
            '#[test]\nfn owner() { if false { build_and_run_fixture("arith.rf"); } build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "arith.rf",
            False,
            "if false branch does not run",
        ),
        (
            '#[test]\nfn owner() { discard!(build_and_run_fixture("arith.rf")); build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "hello.rf",
            True,
            "real load after unknown macro",
        ),
        (
            '#[test]\nfn owner() { discard!(build_and_run_fixture("arith.rf")); build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "arith.rf",
            False,
            "unknown macro argument is skipped",
        ),
        (
            '#[test]\nfn owner() { build_and_run_fixture({ { "hello.rf" } }); }\n',
            "owner",
            "hello.rf",
            True,
            "final block is the tail",
        ),
        (
            '#[test]\nfn owner() { build_and_run_fixture({ noop!{} "hello.rf" }); }\n',
            "owner",
            "hello.rf",
            True,
            "macro statement before the tail",
        ),
        (
            '#[test]\nfn owner() { match 1 { | 0 | 1 => { build_and_run_fixture("hello.rf"); }, _ => {} } }\n',
            "owner",
            "hello.rf",
            True,
            "match arm bars are a pattern",
        ),
        (
            '#[test]\nfn owner() { let n = "fib.rf"; build_and_run_fixture(n); build_and_run_fixture("hello.rf"); }\n',
            "owner",
            "hello.rf",
            False,
            "unsupported loader poisons the body",
        ),
    ]
    for source, owner, fixture, expected, why in cases:
        if load_ok(source, owner, fixture) != expected:
            fail(f"scan self-check: {why}")

    def assert_ok(source: str, owner: str, fixture: str) -> list[str]:
        import pathlib

        real = pathlib.Path.read_text
        pathlib.Path.read_text = lambda self, *a, **k: source
        try:
            return asserted_outputs(pathlib.Path("x.rs"), owner, fixture)
        finally:
            pathlib.Path.read_text = real

    shadow = (
        '#[test]\nfn owner() {\n'
        '    let r = build_and_run_fixture("hello.rf");\n'
        '    { let r = build_and_run_fixture("div_zero.rf"); }\n'
        '    assert_ran(&r, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(shadow, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a shadow in an inner block must not move the outer assertion")
    if assert_ok(shadow, "owner", "div_zero.rf") != []:
        fail("scan self-check: an inner-block binding must not credit the outer fixture")
    prefix = (
        '#[test]\nfn owner() {\n'
        '    let r = build_and_run_fixture("hello.rf");\n'
        '    assert_ran(&r, 0, "h".strip_suffix("x").unwrap_or("hello\\n"));\n'
        '}\n'
    )
    if assert_ok(prefix, "owner", "hello.rf") != []:
        fail("scan self-check: a literal prefix of an expression is not the asserted bytes")
    # Unsupported sibling in both orders.
    first_unsupported = (
        '#[test]\nfn owner() { let n = "fib.rf"; build_and_run_fixture(n); '
        'build_and_run_fixture("hello.rf"); }\n'
    )
    second_unsupported = (
        '#[test]\nfn owner() { build_and_run_fixture("hello.rf"); '
        'let n = "fib.rf"; build_and_run_fixture(n); }\n'
    )
    if load_ok(first_unsupported, "owner", "hello.rf"):
        fail("scan self-check: an unsupported load before a literal must poison the body")
    if load_ok(second_unsupported, "owner", "hello.rf"):
        fail("scan self-check: an unsupported load after a literal must poison the body")
    # An assertion written directly inside a match arm is evaluated in the
    # test's own scope.
    in_match = (
        '#[test]\nfn owner() {\n'
        '    let r = build_and_run_fixture("hello.rf");\n'
        '    match 1 {\n'
        '        _ => { assert_ran(&r, 0, "hello\\n"); }\n'
        '    }\n'
        '}\n'
    )
    if assert_ok(in_match, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: an assertion inside a match arm is the test's own")
    # disabled block-ended statements and closures
    # returned by break are not evidence, while a live loader after a
    # disabled block is still seen.
    if load_ok(
        '#[test]\nfn owner() { #[cfg(any())] { let _ = 0; build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a loader after a statement inside a disabled block must not count")
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] { let _ = 0; } build_and_run_fixture("hello.rf"); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a live loader after a disabled block must count")
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if true {} build_and_run_fixture("hello.rf"); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a live loader after a disabled if must count")
    if load_ok(
        '#[test]\nfn owner() { drop(loop { break || { build_and_run_fixture("hello.rf"); }; }); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a closure returned by break must not count")
    # a disjunction after break is live; a labelled closure
    # is not called.
    if not load_ok(
        '#[test]\nfn owner() { let flag = false; let _ = loop { break flag || { build_and_run_fixture("hello.rf"); true }; }; }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a disjunction after break must count")
    if load_ok(
        "#[test]\nfn owner() { drop(loop { break 'outer || { build_and_run_fixture(\"hello.rf\"); }; }); }\n",
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a labelled closure returned by break must not count")
    # a disabled conditional with a block header hides its
    # body; an attribute run before a disabled if still stops there.
    if load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if { true } { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a disabled conditional with a block header hides its body")
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] #[allow(unused)] if true {} build_and_run_fixture("hello.rf"); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a live loader after a disabled attributed if must count")
    # a continued or postfix header is still disabled, while
    # a live block after a disabled conditional is seen.
    if load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if { true } && true { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a continued disabled condition hides its body")
    if load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if { Some(true) }.is_some() { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a postfix disabled condition hides its body")
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if true {} { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a live block after a disabled conditional must count")
    # nested bindings, pattern bindings and an
    # unsupported loader must not credit a fixture's stdout.
    nested = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    let _x = { let run = build_and_run_fixture("div_zero.rf"); '
        'assert_trapped(&run, "before\\n", "err"); };\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(nested, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a nested binding must not steal the outer assertion")
    if assert_ok(nested, "owner", "div_zero.rf") != ["before\n"]:
        fail("scan self-check: a nested binding owns its own assertion")
    if_let = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if let Some(run) = Some({ build_and_run_fixture("div_zero.rf") }) { '
        'assert_trapped(&run, "before\\n", "err"); }\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(if_let, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: an if-let pattern shadows inside its body only")
    if assert_ok(if_let, "owner", "div_zero.rf") != []:
        fail("scan self-check: an if-let body sees the shadowing binding")
    unsupported = (
        '#[test]\nfn owner() {\n'
        '    let n = "fib.rf"; build_and_run_fixture(n);\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(unsupported, "owner", "hello.rf") != []:
        fail("scan self-check: an unsupported loader poisons the stdout rows too")
    # a pattern body followed by a standalone
    # block, an array assignment target and a match guard.
    pattern_block = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if let Some(run) = Some(build_and_run_fixture("div_zero.rf")) { '
        'assert_trapped(&run, "before\\n", "err"); } { '
        'assert_ran(&run, 0, "hello\\n"); }\n'
        '}\n'
    )
    if assert_ok(pattern_block, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a standalone block after an if-let body sees the outer binding")
    if assert_ok(pattern_block, "owner", "div_zero.rf") != []:
        fail("scan self-check: the if-let body sees the shadowing binding")
    array_assign = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    [run] = [build_and_run_fixture("div_zero.rf")];\n'
        '    assert_trapped(&run, "before\\n", "err");\n'
        '}\n'
    )
    if assert_ok(array_assign, "owner", "hello.rf") != []:
        fail("scan self-check: an array assignment ends the old loader binding")
    guard = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    match Some(1) { Some(_) if !run.stdout.is_empty() => { '
        'assert_ran(&run, 0, "hello\\n"); }, _ => {} }\n'
        '}\n'
    )
    if assert_ok(guard, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a match guard reads the outer binding")

    # nested control headers, struct patterns and the
    # xor operator stay disabled; a live block after a disabled if-let is seen;
    # a keyword followed by `!` is not a macro invocation.
    for source, why in [
        (
            '#[test]\nfn owner() { #[cfg(any())] if if true { true } else { false } { build_and_run_fixture("hello.rf"); } }\n',
            "a disabled if whose header is an if expression hides its body",
        ),
        (
            '#[test]\nfn owner() { #[cfg(any())] if match true { _ => true } { build_and_run_fixture("hello.rf"); } }\n',
            "a disabled if whose header is a match expression hides its body",
        ),
        (
            '#[test]\nfn owner() { #[cfg(any())] if { 1 } ^ { 0 } == 1 { build_and_run_fixture("hello.rf"); } }\n',
            "a disabled if with an xor header hides its body",
        ),
        (
            '#[test]\nfn owner() { #[cfg(any())] if let Run { .. } = build_and_run_fixture("div_zero.rf") { build_and_run_fixture("hello.rf"); } }\n',
            "a disabled if-let with a struct pattern hides its body",
        ),
    ]:
        if load_ok(source, "owner", "hello.rf"):
            fail("scan self-check: " + why)
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if let Some(_) = None::<Run> {} { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a live block after a disabled if-let must count")
    if load_ok(
        '#[test]\nfn owner() { let n = "fib.rf"; if !build_and_run_fixture(n).stdout.is_empty() {} build_and_run_fixture("hello.rf"); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a keyword bang is not a macro; the nonliteral slot poisons the body")
    if not load_ok(
        '#[test]\nfn owner() { if !build_and_run_fixture("hello.rf").stdout.is_empty() {} }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a negated literal condition is a load")
    # a match guard's assertion and write are scanned; an
    # assignment scans its right side first; a field write and a parenthesised
    # comparison do not lose or keep credit wrongly.
    guard_assert = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    match () { _ if { assert_ran(&run, 0, "hello\\n"); true } => (), _ => () }\n'
        '}\n'
    )
    if assert_ok(guard_assert, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: an assertion in a match guard is credited")
    guard_write = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    match () { _ if { [run] = [build_and_run_fixture("div_zero.rf")]; true } => '
        '{ assert_trapped(&run, "before\\n", "err"); }, _ => {} }\n'
        '}\n'
    )
    if assert_ok(guard_write, "owner", "hello.rf") != []:
        fail("scan self-check: a write in a match guard ends the old loader binding")
    compare = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    let _ = (run.status) == 0;\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(compare, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a parenthesised comparison operand is not an assignment target")
    rhs_assert = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    [run] = [{ assert_ran(&run, 0, "hello\\n"); build_and_run_fixture("div_zero.rf") }];\n'
        '    assert_trapped(&run, "before\\n", "err");\n'
        '}\n'
    )
    if assert_ok(rhs_assert, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: the right side of an assignment runs in the old scope")
    field_write = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    run.stdout = build_and_run_fixture("div_zero.rf").stdout;\n'
        '    assert_ran(&run, 0, "before\\n");\n'
        '}\n'
    )
    if assert_ok(field_write, "owner", "hello.rf") != []:
        fail("scan self-check: a result-field write ends the old loader binding")
    if load_ok(
        '#[test]\nfn owner() { let n = 1; #[allow(unused)] fn \u2160inner() { build_and_run_fixture("hello.rf"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a nested function with a decimal-letter name is not the owner's load")
    # disabled headers with struct
    # patterns, const blocks, generic arrows and async blocks stay hidden;
    # later let-chain bindings apply to later conjuncts and the body; grouped
    # and field targets invalidate their base; a raw-keyword macro is inert.
    for body, why in [
        (
            '#[cfg(any())] for Run { .. } in [build_and_run_fixture("div_zero.rf")] { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); }',
            "a disabled for over a struct pattern hides its body",
        ),
        (
            '#[cfg(any())] if const { true } { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); }',
            "a disabled if with a const block hides its body",
        ),
        (
            '#[cfg(any())] if async { true }.await { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); }',
            "a disabled if with an async block hides its body",
        ),
        (
            '#[cfg(any())] if true && let Run { .. } = build_and_run_fixture("div_zero.rf") { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); }',
            "a disabled if with a let-chain struct pattern hides its body",
        ),
    ]:
        if load_ok('#[test]\nfn owner() { ' + body + ' }\n', "owner", "hello.rf"):
            fail("scan self-check: " + why)
        if load_ok('#[test]\nfn owner() { ' + body + ' }\n', "owner", "div_zero.rf"):
            fail("scan self-check: " + why + " (iterator load)")
    if not load_ok(
        '#[test]\nfn owner() { #[cfg(any())] if let Some(_) = None::<fn() -> bool> {} { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); } }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: an arrow inside a generic type does not close it early; the live block after the disabled if-let counts")
    if load_ok(
        '#[test]\nfn owner() { macro_rules! r#if { ($e:expr) => {} } r#if!({ let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\\n"); }); }\n',
        "owner",
        "hello.rf",
    ):
        fail("scan self-check: a raw-keyword macro argument is not a load")
    if not load_ok(
        '#[test]\nfn owner() { macro_rules! r#if { ($e:expr) => {} } r#if!({ build_and_run_fixture("hello.rf"); }); build_and_run_fixture("arith.rf"); }\n',
        "owner",
        "arith.rf",
    ):
        fail("scan self-check: a live load after a raw-keyword macro counts")
    chain = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if true && let Some(run) = Some(build_and_run_fixture("div_zero.rf")) { assert_trapped(&run, "before\\n", "err"); }\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(chain, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a later let-chain binding applies only to the body")
    if assert_ok(chain, "owner", "div_zero.rf") != []:
        fail("scan self-check: a let-chain binding is not the outer fixture")
    for body, why in [
        (
            '(run.stdout,) = (build_and_run_fixture("div_zero.rf").stdout,);',
            "a tuple field target ends the old loader binding",
        ),
        (
            '(run).stdout = build_and_run_fixture("div_zero.rf").stdout;',
            "a grouped field target ends the old loader binding",
        ),
        (
            '((run,),) = ((build_and_run_fixture("div_zero.rf"),),);',
            "a nested tuple target ends the old loader binding",
        ),
    ]:
        target = (
            '#[test]\nfn owner() {\n'
            '    let mut run = build_and_run_fixture("hello.rf");\n'
            '    ' + body + '\n'
            '    assert_ran(&run, 0, "before\\n");\n'
            '}\n'
        )
        if assert_ok(target, "owner", "hello.rf") != []:
            fail("scan self-check: " + why)
    element = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    let _ = (run = build_and_run_fixture("div_zero.rf"), { assert_ran(&run, 0, "before\\n"); });\n'
        '}\n'
    )
    if assert_ok(element, "owner", "hello.rf") != []:
        fail("scan self-check: an assignment inside a tuple element ends the old binding before the next element")
    # A call argument and an index *read* keep the old loader binding, while
    # an index write ends it.
    retained = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    consume(run, 1);\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(retained, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a call argument is not an assignment target")
    index_write = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    slots[0] = run;\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(index_write, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: reading the binding in an index assignment keeps it")
    scoped = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if true { let run = build_and_run_fixture("div_zero.rf"); assert_trapped(&run, "before\\n", "err"); }\n'
        '    assert_ran(&run, 0, "hello\\n");\n'
        '}\n'
    )
    if assert_ok(scoped, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a let inside a plain if body does not leak out")
    if assert_ok(scoped, "owner", "div_zero.rf") != ["before\n"]:
        fail("scan self-check: the inner if binding keeps its own assertion and does not take the outer fixture's")
    # labeled blocks, open-ended
    # ranges and qualified paths stay inside a header; a reference pattern in
    # a let chain still finds its body; a field label in a struct pattern
    # does not shadow the outer name; index expressions run before the write
    # invalidates the base; a raw identifier names the same binding as its
    # plain spelling; a block tail after a control statement is the literal.
    for body, want, why in [
        (
            "#[cfg(any())] if let Some(_) = 'x: { Some(1) } { let run = build_and_run_fixture(\"hello.rf\"); assert_ran(&run, 0, \"hello\\n\"); }",
            [],
            "a labeled block inside a disabled condition is not the body",
        ),
        (
            '#[cfg(any())] for i in 0.. {} { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\n"); }',
            ["hello\n"],
            "an open-ended range is the iterator; the block after the disabled for is live",
        ),
        (
            '#[cfg(any())] if let Some(_) = <Option<bool>>::None {} { let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\n"); }',
            ["hello\n"],
            "a qualified path in a disabled condition leaves the following block live",
        ),
    ]:
        if assert_ok('#[test]\nfn owner() {\n' + body + '\n}\n', "owner", "hello.rf") != want:
            fail("scan self-check: " + why)
    reference_chain = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if true && let &&Some(ref run) = &&Some(build_and_run_fixture("div_zero.rf")) { assert_trapped(&run, "before\n", "err"); }\n'
        '    assert_ran(&run, 0, "hello\n");\n'
        '}\n'
    )
    if assert_ok(reference_chain, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a reference pattern in a let chain still ends at its equals sign")
    if assert_ok(reference_chain, "owner", "div_zero.rf") != []:
        fail("scan self-check: a reference pattern binding is not the outer fixture")
    field_label = (
        '#[test]\nfn owner() {\n'
        '    let stdout = build_and_run_fixture("hello.rf");\n'
        '    if true && let Some(Run { stdout: _, .. }) = Some(build_and_run_fixture("div_zero.rf")) { assert_ran(&stdout, 0, "hello\n"); }\n'
        '}\n'
    )
    if assert_ok(field_label, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a struct field label does not shadow the outer binding")
    index_expression = (
        '#[test]\nfn owner() {\n'
        '    let mut run = build_and_run_fixture("hello.rf");\n'
        '    let mut slots = [0];\n'
        '    slots[{ run = build_and_run_fixture("div_zero.rf"); 0 }] = 1;\n'
        '    assert_ran(&run, 0, "before\n");\n'
        '}\n'
    )
    if assert_ok(index_expression, "owner", "hello.rf") != []:
        fail("scan self-check: an assignment inside an index expression runs before the base is invalidated")
    for body, why in [
        (
            'r#run = build_and_run_fixture("div_zero.rf"); assert_ran(&run, 0, "before\n");',
            "a raw-identifier write ends the plain binding",
        ),
        (
            'let r#run = build_and_run_fixture("div_zero.rf"); assert_ran(&run, 0, "before\n");',
            "a raw-identifier let shadows the plain binding",
        ),
    ]:
        source = (
            '#[test]\nfn owner() {\n'
            '    let run = build_and_run_fixture("hello.rf");\n'
            '    ' + body + '\n'
            '}\n'
        )
        if assert_ok(source, "owner", "hello.rf") != []:
            fail("scan self-check: " + why)
    raw_loader = (
        '#[test]\nfn owner() {\n'
        '    let run = r#build_and_run_fixture("hello.rf");\n'
        '    r#assert_ran(&run, 0, "hello\n");\n'
        '}\n'
    )
    if assert_ok(raw_loader, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a raw loader and assertion name the same helper")
    raw_nonliteral = (
        '#[test]\nfn owner() {\n'
        '    let name = 1;\n'
        '    r#build_and_run_fixture(name);\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    assert_ran(&run, 0, "hello\n");\n'
        '}\n'
    )
    if load_ok(raw_nonliteral, "owner", "hello.rf"):
        fail("scan self-check: a raw helper call with a nonliteral slot poisons the body")
    combining_macro = (
        'macro_rules! demo\u05b0 { ($e:expr) => {} }\n'
        '#[test]\nfn owner() { demo\u05b0!({ let run = build_and_run_fixture("hello.rf"); assert_ran(&run, 0, "hello\n"); }); }\n'
    )
    if load_ok(combining_macro, "owner", "hello.rf"):
        fail("scan self-check: a combining mark continues the macro name, so its argument is inert")
    control_tail = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture({ if true {} "hello.rf" });\n'
        '    assert_ran(&run, 0, { if true {} else {} "hello\n" });\n'
        '}\n'
    )
    if assert_ok(control_tail, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a block tail after a control statement is the literal argument")
    compound_raw = (
        '#[test]\nfn owner() {\n'
        '    let run = build_and_run_fixture("hello.rf");\n'
        '    if let Some(r#run) = Some(build_and_run_fixture("div_zero.rf")) { assert_trapped(&r#run, "before\n", "err"); }\n'
        '    assert_ran(&run, 0, "hello\n");\n'
        '}\n'
    )
    if assert_ok(compound_raw, "owner", "hello.rf") != ["hello\n"]:
        fail("scan self-check: a raw identifier in a compound pattern shadows the plain binding")
    if assert_ok(compound_raw, "owner", "div_zero.rf") != []:
        fail("scan self-check: a compound-pattern raw identifier binding is not the outer fixture")


self_test()

if errors:
    print(f"repo-checks: {len(errors)} problem(s) found", file=sys.stderr)
    for item in errors:
        print(f"  - {item}", file=sys.stderr)
    sys.exit(1)

print(f"repo-checks: passed ({len(files)} tracked files checked)")
