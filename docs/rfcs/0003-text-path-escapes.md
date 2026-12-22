# RFC 0003: Escape control characters in text paths

- **Status:** Accepted
- **Author:** mryunqi (@lvyunqi)
- **Created:** 2026-12-22
- **Supersedes:** None
- **Superseded by:** None
- **Decision:** Accepted 2026-12-22 by the owner.

## Summary

The diagnostics, trap and driver-error formats promise a fixed number of
lines, and they also promise to show the source path exactly as it was given.
A path may contain a line feed (or a carriage return). Written raw, such a
path splits a diagnostic's three lines and a driver error's single line into
more lines. This RFC defines a reversible text escape for the path in text
form; JSON keeps the path as a JSON string.

## Motivation

On the current implementation a diagnostic for an input path that contains a
line feed is four lines rather than the three REQ-073 requires; a driver
error about the same path is two lines rather than the single line REQ-077
requires. Both requirements hold at once only while the path has no line
break. A path is arbitrary OS text, so a compiler that claims both must say
what happens to a path with a control character.

## Scope and non-goals

**REQ-001.** In text output, a source path that contains a backslash, a line
feed (U+000A), or a carriage return (U+000D) is written with those three
characters escaped as \\, \n, and \r, in every text message a path
appears in: a diagnostic, a runtime trap, and a driver error. The escape is
reversible: a path without those characters is unchanged, and escaping a path
and unescaping the three sequences gives the same path.
**REQ-002.** JSON output is unchanged: the `file` field of a diagnostic is
the path string itself, escaped by the normal JSON string rules.

## Proposed design

A text path goes through one escape function: `\` becomes `\\`, a line feed
becomes `\n`, and a carriage return becomes `\r`. Any other character is
written as is. The three sequences are the ones a C-like reader expects, and
the result is unambiguous because a raw backslash is escaped too.

## Alternatives considered

- **Do nothing.** Leaves the two requirements in conflict for such paths.
- **Escape only line feeds.** A path ending in a backslash before the line
  feed would become ambiguous; escaping the backslash too is needed for a
  reversible rule.
- **Reject a path with a control character as a usage error.** Not a welcome
  change: a valid filesystem name is not the compiler's to refuse.

## Trade-offs and risks

- A path with a backslash now prints the backslash twice in text output.
  JSON output is unchanged and remains the exact path.

## Verification

| Requirement | Method |
| --- | --- |
| REQ-001 | `tests/diagnostics.rs::text_path_escapes_line_breaks`: a path with a line feed still yields exactly three diagnostic lines, starting with the escaped path; driver error is one line with the escaped path |
| REQ-002 | the JSON form of the same case carries the raw path in `file` |

## Compatibility and migration

Compatible: paths without a backslash or line break read exactly as before.

## Decision

Accepted 2026-12-22 by the owner, early in M1.
