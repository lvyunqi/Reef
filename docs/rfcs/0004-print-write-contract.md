# RFC 0004: State the print write contract as bytes, not one system call

- **Status:** Accepted
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-22
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Accepted 2026-12-22 by the owner.

## Summary

REQ-064 promises that `print` writes its line "with a single write operation
to file descriptor 1". That is not what the compiler does: a line longer than
the print buffer is written in chunks, and the compiler's write loop may retry
after a short write. This RFC restates the requirement as what the language
actually promises — the bytes and their order — and says what happens when a
write cannot progress.

## Motivation

The implementation caps a function's print buffer at 1 KiB. A 1,024-byte
literal plus its line feed is 1,025 bytes; the intermediate representation
splits the text and the newline into more than one write call even when each
write is accepted whole. The text of REQ-064 is therefore false for any line
over the cap. The requirement also leaves a permanent write failure (a
zero-byte write or an error other than interruption or transient
unwritability) undefined: the write loop stops and the program continues, so
the bytes the failed write did not accept are lost without a diagnostic.

## Scope and non-goals

**REQ-001.** The observable contract of `print` is the bytes written and
their order, not the number of write operations: a line MAY be written with
more than one write operation, and a line longer than the print buffer is
written in chunks.
**REQ-002.** If a write cannot make progress — it returns zero bytes, or an
error other than interruption or a retryable condition — that write attempt
ends without a diagnostic and the program continues; the bytes it did not
accept are not written, and later writes are still attempted.
**REQ-003.** A write that fails with interruption or a retryable condition
is retried; the logical output MUST still be the complete line.

## Proposed design

Replace the single-write sentence of REQ-064 with the above. No code change:
the implementation already behaves this way.

## Alternatives considered

- Do nothing. Leaves the specification false for long lines.
- Mandate a single write per line. The implementation cannot meet it: the
  buffer is capped at 1 KiB so the frame does not grow with the source.

## Trade-offs and risks

None known. The observable output for a successfully written line is
unchanged.

## Verification

| Requirement | Method |
| --- | --- |
| REQ-001 | `tests/e2e.rs::req_062_buffer_boundary_is_exact` covers lines at and around the 1 KiB cap |
| REQ-002 | `tests/e2e.rs::req_064_write_failure_ends_the_attempt_and_the_program_continues` |
| REQ-003 | `tests/e2e.rs::req_064_output_before_trap` |

## Compatibility and migration

Compatible; this is a clarification of an existing implementation.

## Decision

Accepted 2026-12-22 by the owner.
