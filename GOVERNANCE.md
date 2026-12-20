# Governance

This document describes how the Reef project is organized, how decisions are
made, and how changes reach the main branch. It is versioned with the
repository. The key words MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY are used
as described in RFC 2119 and RFC 8174.

## 1. Scope

Reef is a programming language project. Its primary users are AI coding
agents and the developers who work with them. Project decisions are judged
against the project goals recorded in the repository's design documents.
Governance covers source code, documentation, design records, the test suite,
CI configuration, and community spaces managed by the project.

## 2. Roles

**Owner.** The repository owner is the project's final decision maker and
administrator. The current owner is the GitHub account
[lvyunqi](https://github.com/lvyunqi). The owner controls repository settings,
branch protection, releases, and access.

**Maintainers.** Maintainers review contributions and merge pull requests.
Until a maintainer team is chartered by the owner, the owner is the only
maintainer. Additional maintainers are appointed by the owner in a governance
change and listed in this document.

**Contributors.** Anyone who submits an issue, review, or pull request under
the Code of Conduct is a contributor. Contribution does not transfer ownership
of project assets or decision rights.

## 3. Decisions

Routine changes (bug fixes, tests, documentation, CI maintenance) are decided
through normal pull-request review.

Significant changes require a Request for Comments (RFC). At least the
following require an RFC:

- language syntax, static semantics, runtime semantics, or the specification;
- memory, concurrency, error-handling, or module/package models;
- public toolchain architecture, command-line interfaces, and compiler/runtime
  outputs that users depend on;
- the compatibility and release policy;
- changes to this governance document or the Code of Conduct.

The RFC process is described in [RFCs](docs/rfcs/README.md). RFCs are public,
written in English, and decided by the owner after a comment period of at
least seven calendar days counted from the last substantive revision. A
decision is recorded in the RFC itself (Accepted or Rejected) with a short
rationale. Accepted RFCs are normative for the areas they cover until
superseded by another accepted RFC.

Changes that do not require an RFC follow lazy consensus in review: a pull
request is accepted when the required checks pass, the required review is
resolved, and no unresolved blocking concern remains. The owner resolves
disagreement.

## 4. Branches, commits, and merges

- `main` is the default branch and the only long-lived branch. It is protected:
  changes reach it only through pull requests. The owner MAY bypass protection
  only to restore the build or remediate a security issue; every bypass MUST be
  followed by a pull request documenting the change.
- Work is done on short-lived branches named `<type>/<short-kebab-summary>`,
  for example `design/initial-proposal` or `fix/overflow-diagnostic-span`.
  `<type>` is one of the Conventional Commits types listed in
  [CONTRIBUTING.md](CONTRIBUTING.md).
- Pull request titles MUST follow Conventional Commits 1.0.0. Squash merges use
  the pull request title as the commit subject.
- Only squash merging is enabled. The head branch is deleted after merge.
- Every commit MUST carry a `Signed-off-by` trailer matching the Developer
  Certificate of Origin 1.1. The sign-off states that the contributor has the
  right to submit the work under the Apache License 2.0.

## 5. Review and required checks

A pull request MUST pass all required status checks configured for `main`
before it is merged. As of this version the required check is `repo-checks`,
the repository validation job in `.github/workflows/ci.yml`. Required checks
are enforced by branch protection, including for the owner.

A pull request MUST have at least one approval from a maintainer other than
its author. While the project has a single maintainer, the owner is the only
reviewer and may merge their own pull request after the required checks pass.
When a second maintainer is appointed, the owner enables required approving
reviews in branch protection and this self-merge exception ends.

Builds and tests MUST run in CI. Contributors MUST NOT make a pull request's
merge depend on local build or test output; CI results on the pull request
head are authoritative.

## 6. Releases

Before 1.0.0 the language, toolchain, and public interfaces are unstable and
breaking changes are expected. Once releases exist they are tagged
`vMAJOR.MINOR.PATCH` following Semantic Versioning 2.0.0, created from `main`
with annotated tags, and accompanied by release notes derived from
[CHANGELOG.md](CHANGELOG.md). Release artifacts are produced by CI from the
tagged commit. The compatibility policy for post-1.0 releases is itself an RFC
and does not exist yet.

## 7. Conflict of interest and conduct

Maintainers make decisions on technical merit and record them in public
issues, RFCs, or pull requests. Participation is governed by the
[Code of Conduct](CODE_OF_CONDUCT.md). Governance concerns are raised privately
with the owner.

## 8. Amendments

Amendments to this document follow the RFC process. The owner merges the
amended document after the comment period. The current version is 1.0.0,
adopted on 2026-12-20.
