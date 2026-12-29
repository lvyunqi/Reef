# Requests for Comments

An RFC is the project's mechanism for deciding significant changes. Read
[GOVERNANCE.md](../../GOVERNANCE.md) for which changes need one and how the
decision is made.

## Decision index

| RFC | Status | Scope |
| --- | --- | --- |
| [0001](0001-nesting-limit.md) | Accepted | Expression and block nesting limits |
| [0002](0002-parameter-limit.md) | Accepted | Function parameter limit |
| [0003](0003-text-path-escapes.md) | Accepted | Escaping paths in text output |
| [0004](0004-print-write-contract.md) | Accepted | Observable bytes and ordering of print writes |
| [0005](0005-m2-memory-and-values.md) | Draft | M2 memory safety and value semantics |
| [0006](0006-m2-records-variants-matching.md) | Draft | M2 records, closed variants and pattern matching |
| [0007](0007-language-consistency-pass.md) | Draft | Language consistency pass before M2 |
| [0008](0008-m2-library-and-client.md) | Accepted | M2 library and client acceptance contract |

The [design index](../design/README.md) uses a separate numbering sequence.
Add a row here when opening an RFC and update its status with the decision.

## Lifecycle

| Status | Meaning |
| --- | --- |
| Draft | Work in progress; open a draft pull request. Not normative. |
| Proposed | Ready for review; open a non-draft pull request titled `docs(rfc): <NNNN> <short title>`. |
| Accepted | Merged to `main` after the comment period and a recorded decision. Normative. |
| Rejected | Merged to `main` with the decision recorded as Rejected. Kept as a public record. |
| Superseded | Replaced by a later accepted RFC, which is linked from both. |
| Implemented | Optional annotation used in the changelog or the RFC header once an accepted RFC is fully implemented. |

RFC numbers are four digits and never reused. Take the next free number when
you open the pull request. Keep the file at
`docs/rfcs/NNNN-short-title.md`.

## Writing an RFC

Copy [0000-template.md](0000-template.md) and keep the section headings.
Keep proposals concrete and falsifiable: say what changes, what stays the
same, how compliance can be verified, and what is explicitly out of scope.

- Write in plain, declarative English.
- Use MUST, MUST NOT, SHOULD, SHOULD NOT, and MAY only in the normative sense
  of RFC 2119 and RFC 8174.
- Give each normative requirement an identifier (`REQ-NNN`) so tests and
  reviews can cite it.
- Do not claim performance, safety, or productivity without a named
  baseline and a measurement method.
- Attach or link benchmark plans, examples, and test cases when they support
  a claim.

## Review and decision

Once an RFC is proposed, the owner opens a comment period of at least seven
calendar days after the last substantive revision. Anyone may comment.
Comments should be technical, specific, and actionable. The author updates
the RFC in place until the owner records a decision in the Status section:
Accepted or Rejected, with a short rationale and, if accepted, any required
follow-up work. The pull request is then merged. If an RFC is accepted first
and implemented later, implementation pull requests reference its number.

## Accepted records are immutable

After an RFC is accepted or rejected, only typographical edits are allowed.
Changes of substance require a new RFC that states which sections it
supersedes. The decision history stays in the repository.
