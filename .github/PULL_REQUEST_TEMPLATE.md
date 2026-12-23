<!--
Title: <type>[(scope)][!]: <description>   (imperative, lowercase, no trailing period, <= 72 characters)
Fill in every section. Delete guidance comments before requesting review.
-->

## Summary

What changes and why, in two or three sentences. Link the issue or RFC this
pull request implements: `Refs: #123` or `Implements RFC 0007`.
<!-- For coordinated work, link the task and current dispatch comment.
     Note any approved scope changes and name the acceptance cases. -->

## Changes

- What was changed, listed as concrete items.

## Verification

How the change is verified in CI. Required checks on this pull request are
the authoritative result; do not paste local build or test output. For
specification or design changes, state which requirement identifiers are
covered.

## Checklist

- [ ] Title follows Conventional Commits 1.0.0 and describes one logical change.
- [ ] Every commit is signed off (`git commit -s`, Developer Certificate of Origin 1.1).
- [ ] The change is scoped to the linked issue or RFC, with no unrelated edits.
- [ ] Documentation, specification text, and `CHANGELOG.md` are updated where
      user-visible behavior or public interfaces change.
- [ ] No secrets, private data, credentials, or generated build output are included.
- [ ] I can explain this change and disclose any material AI assistance in the description.
