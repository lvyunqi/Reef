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
