# Standards and conventions

This document lists the external standards and conventions the repository
adopts. Where a norm is specific to Reef, it is recorded in an accepted RFC
or a design document, not here.

## Normative references

| Area | Standard | How it is used |
| --- | --- | --- |
| Requirement keywords | [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119) and [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174) | MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY in governance, RFCs, and specifications are normative. Lowercase uses are descriptive. |
| Versioning | [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html) | Release tags are `vMAJOR.MINOR.PATCH`. Before 1.0.0 the public interfaces are unstable. |
| Commit messages and pull request titles | [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/) | Every commit and pull request title follows the format. The allowed types are listed in [CONTRIBUTING.md](../CONTRIBUTING.md). |
| Changelog | [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/) | [CHANGELOG.md](../CHANGELOG.md) keeps an Unreleased section and describes user-visible changes. |
| License | [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0) | The project license. SPDX identifier: `Apache-2.0`. |
| Contribution sign-off | [Developer Certificate of Origin 1.1](https://developercertificate.org/) | Every commit carries a `Signed-off-by` trailer matching its author. |
| Code of conduct | [Contributor Covenant 3.0](https://www.contributor-covenant.org/version/3/0/) | Community expectations and the enforcement ladder, adapted in [CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md). |
| Dates and timestamps | [ISO 8601](https://www.iso.org/iso-8601-date-and-time-format.html) and [RFC 3339](https://www.rfc-editor.org/rfc/rfc3339) | Records use ISO 8601 calendar dates (`YYYY-MM-DD`). Timestamps use RFC 3339 in UTC, for example `2026-12-20T15:30:00Z`. |
| Character encoding and line endings | UTF-8, LF | All tracked text files are UTF-8 without byte order mark, with LF line endings and a final newline. |
| Architecture description | [ISO/IEC/IEEE 42010](https://www.iso.org/standard/74393.html) concepts | Design records state stakeholders, concerns, viewpoints, and decisions explicitly. |

## Normative status of records

- Accepted RFCs under [docs/rfcs](rfcs/README.md) are normative decisions for
  the areas they cover.
- The code of conduct and governance document are normative for community and
  project process.
- Draft design documents are proposals, not commitments. They are normative
  only after an RFC that adopts them is accepted.

## Language of record

Project artifacts are written in English. Issue discussions may use other
languages; decisions that bind the project are recorded in English in an
issue, pull request description, RFC, or design document.

## Verification

Rules that can be checked mechanically are enforced by `repo-checks` in
[.github/workflows/ci.yml](../.github/workflows/ci.yml): required files, file
encoding and line endings, Markdown links, M1 guide requirement references,
RFC index coverage, YAML syntax, pinned CI action versions, and pull request
title format. Reviewers check that each link and cited rule supports the
claim made in the text.
