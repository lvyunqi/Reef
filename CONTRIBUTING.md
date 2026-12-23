# Contributing to Reef

Thank you for your interest in Reef. This guide explains how to propose,
write, review, and merge changes. For decision making, roles, and the release
process, read [GOVERNANCE.md](GOVERNANCE.md).

## Ground rules

- Be decent. The [Code of Conduct](CODE_OF_CONDUCT.md) applies to every
  project space.
- Repository artifacts (code, comments, documentation, commit messages, pull
  request titles) are written in English so that contributors everywhere can
  read them. Issue discussions may be in English or Chinese; maintainers
  summarize decisions in English in the issue or RFC.
- By contributing you agree that your contribution is licensed under the
  Apache License 2.0 (see [LICENSE](LICENSE)) and you sign it off under the
  Developer Certificate of Origin 1.1.
- Security problems are not reported through public issues. See
  [SECURITY.md](SECURITY.md).

## Development model

The [development guide](docs/development/README.md) maps changes to compiler
stages, examples, review evidence and release work. See the
[build guide](docs/development/builds.md) to interpret CI measurements.

For coordinated work across nodes, start with the [role skills](AGENTS.md)
and [issue handoff procedure](docs/development/agent-workflow.md).
The designated lead coordinates assignments and can execute
[routine merges for the owner](docs/development/agent-workflow.md#delegated-merge).
The owner remains the sole maintainer. Other contributions follow the
ordinary workflow below.

Reef is built and tested **only in CI**. Do not add instructions that ask
contributors to compile or run tests on their local machine for this
repository, and do not rely on local results when asking for a review. GitHub
Actions on the pull request head is the single source of truth. This rule
also applies to maintainers.

Consequences for contributors:

- You can edit files with any editor or through the GitHub web interface and
  open a pull request; CI validates the change for you.
- If a check fails, read the log in the pull request's Checks tab and push a
  follow-up commit.
- Never treat a passing local run as a substitute for the required checks,
  and never paste local build output as evidence.

## Proposing a change

1. **Small changes** (typos, documentation, a single bug fix, test additions)
   go straight to a pull request. For a bug, open an issue first if the fix
   is not obvious.
2. **Design changes** need an issue for discussion and, when they affect
   language semantics, toolchain interfaces, compatibility, or governance, an
   RFC. Read [docs/rfcs/README.md](docs/rfcs/README.md) and use the RFC
   template. Open the RFC as a pull request; do not merge it yourself.
3. **Significant implementation work** should reference the accepted RFC or
   the approved issue that authorizes it.

## Branch and pull request workflow

1. Create a branch from `main` in this repository (maintainers) or in your
   fork (external contributors). Name it `<type>/<short-kebab-summary>`, where
   `<type>` is a Conventional Commits type in lowercase, for example
   `docs/fix-typo-in-standards` or `design/initial-proposal`.
2. Make focused commits. One logical change per commit; keep unrelated
   formatting out of the same pull request.
3. Sign off every commit: `git commit -s`. The trailer reads
   `Signed-off-by: Your Name <you@example.com>` and must match the commit
   author.
4. Push the branch, open a pull request into `main`, and fill in the template.
5. Keep the pull request title in Conventional Commits form. Titles are checked
   by CI.
6. Treat review comments as required work or respond to each one. Mark a
   thread resolved only when it is addressed or explicitly deferred.

Use "Draft pull request" while the change is not ready for review.

## Commit and pull request conventions

Commits and pull request titles follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):

```
<type>[(scope)][!]: <description>

[optional body, wrapped at 72 columns]

[optional forward references]

Signed-off-by: Your Name <you@example.com>
```

Allowed types:

| Type | Use for |
| --- | --- |
| `feat` | a new user-visible capability |
| `fix` | a bug fix |
| `docs` | documentation and design records |
| `style` | formatting only, no behavior change |
| `refactor` | restructuring that neither fixes a bug nor adds a feature |
| `perf` | a performance improvement |
| `test` | adding or correcting tests |
| `build` | build system or dependency changes |
| `ci` | CI configuration and scripts |
| `chore` | maintenance that does not fit the above |
| `revert` | reverting an earlier commit |

Rules:

- Description is imperative, lowercase, without a trailing period, and the
  full subject line is at most 72 characters.
- Breaking changes add `!` after the type or scope and a `BREAKING CHANGE:`
  footer explaining what breaks.
- Reference issues and RFCs in the body, for example `Refs: #12` or
  `Closes #12`. Do not put issue numbers in the subject.
- Squash merging uses the pull request title for the squashed commit subject;
  the pull request description supplies the body. Write both with that in mind.
- Do not use merge commits or rebase merges on `main`.

## Pull request checklist

The checklist lives in [.github/PULL_REQUEST_TEMPLATE.md](.github/PULL_REQUEST_TEMPLATE.md).
In short, before requesting review make sure that:

- the change is linked to an issue or RFC and does what that record says;
- the pull request title is a valid Conventional Commits title;
- every commit is signed off;
- documentation, specification text, and changelog entries are updated when
  user-visible behavior or a public interface changes;
- no secrets, private data, or generated build output are committed.

AI-assisted contributions are welcome. The human submitter is responsible for
the content, must be able to explain it, and should disclose material AI
assistance in the pull request description.

## Review and merge

- A pull request needs passing required checks and at least one maintainer
  approval. The reviewer checks correctness, scope, tests or specification
  coverage, and whether the record (issue, RFC, changelog) matches the change.
- While the project has one maintainer, the owner may merge their own pull
  request after the checks pass and the review period in GOVERNANCE.md has
  elapsed.
- Only squash merge is enabled. After merging, the head branch is deleted.
  Delete your remote branch if you worked in a fork.

## Documentation style

- Write plain, declarative technical English. State facts, decisions, and
  consequences; avoid marketing language, filler, and unverified claims.
- Use the requirement keywords MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY in
  normative text only, as defined by RFC 2119 and RFC 8174.
- Dates in records are ISO 8601 calendar dates. Timestamps are RFC 3339 in UTC.
- Files are UTF-8 with LF line endings and end with a single newline. Do not
  leave trailing whitespace. See `.editorconfig` and `.gitattributes`.
- RFCs never change after acceptance except for typographical fixes. To change
  a decision, write a new RFC that supersedes the old one.
- Do not name models, model versions, or AI tools in artifacts, review
  records, commit messages, or pull request text. Record what was reviewed
  and what was found, not which tool produced it. Naming third-party projects
  that the work actually depends on or cites, such as Rattle, is allowed.

## Repository checks

The `repo-checks` job runs `scripts/check_repo.py`. It validates required
files, UTF-8 and LF formatting, relative Markdown links, M1 guide requirement
references, RFC index coverage, YAML syntax, pinned action versions, and the
pull request title. Use the checks on the pull request head for verification.

## Questions

Open an issue with a clear question, or raise it on the relevant RFC or pull
request. Private conduct reports go through the channels in
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
