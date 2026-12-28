# Design documents

Design documents record proposals and reasoning that are broader than a single
RFC. They are written before a decision is requested and are not normative on
their own. A design document becomes a project commitment only when an RFC
adopts it (see [GOVERNANCE.md](../../GOVERNANCE.md) section 3).

| Number | Title | Status |
| --- | --- | --- |
| [0001](0001-initial-proposal.md) | Reef: initial design proposal | Draft for review |
| [0002](0002-language-and-tooling.md) | Language and tools for reviewable changes | Draft for review |
| [0003](0003-structured-repair-actions.md) | Structured repair actions for diagnostics | Draft for review |
| [0004](0004-m2-library-and-client.md) | M2 from a single file to a library and client | Draft for review |

Start with 0002 for design goals and 0004 for the proposed M2 language,
compiler, tools and [implementation steps](../development/m2-delivery.md).
The [delivery plan](../development/roadmap.md) connects the milestones.
0001 records the original alternatives. Its `REQ` numbers are local to
that document. Cite [M1 requirements](../spec/README.md) with their
specification file and keep [accepted RFCs](../rfcs/README.md) separate
from proposals with the same number.

Review records are kept with the documents they concern. The independent
review that shaped document 0001 is in
[reviews/2026-12-20-design-review.md](reviews/2026-12-20-design-review.md).

## Status values

- **Draft for review.** Circulated for comment. Content may change.
- **Adopted.** An accepted RFC makes this document or a named part of it
  normative. The adopting RFC is linked in the document header.
- **Withdrawn.** No longer under consideration. Kept as a record.
- **Superseded.** Replaced by a later document, which is linked here.

## Conventions

Documents follow [docs/STANDARDS.md](../STANDARDS.md). Requirements that are
intended to become normative use identifiers `REQ-NNN` and the keywords of
RFC 2119 and RFC 8174. A requirement marked *provisional* is part of the
current proposal but expected to change before adoption. Effort estimates are
calendar ranges for a small full-time team and are not commitments.
