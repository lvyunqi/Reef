# 0003. Structured repair actions for diagnostics

**Draft for review.** No adopting RFC. The [M1 specification](../spec/README.md)
and [accepted decisions](../rfcs/README.md) describe current behavior; this
proposal changes no M1 rule and adds no public interface. It records an
internal direction the review rounds asked for: the help text a diagnostic
prints and the edit a repair test applies should come from the same data.

## Problem

A diagnostic's help is one English sentence assembled at the reporting site,
and the repair-verification table in `compiler/tests/diagnostics.rs` applies
hand-written source edits beside it. The two paths are only checked to agree
by reading them: the table asserts the exact help text, then applies its own
edits and re-checks the result. Nothing forces the edits to be the edits the
sentence describes.

The review32 finding that exposed this: `return print(1,` asked to write an
argument after the comma, close the `print` call and return a value, then
listed `)` and `}` as still owed, repeating the `print` closer. The table
row applied `print(1); return 0; }`, dropping the comma and the requested
argument, and passed because the help string and the edit were asserted
separately. A second row completed a moved call to `print(1)` where the
help said to move `u(1)`.

## Proposal

A diagnostic may carry an optional list of structured repair actions beside
its prose. The prose is rendered from the same data the actions describe,
and a test applies the actions instead of writing edits by hand.

```rust
pub enum RepairAction {
    /// Insert text at a byte offset in the source.
    Insert { offset: usize, text: String },
    /// Replace the byte range with text.
    Replace { start: usize, end: usize, text: String },
    /// Remove the byte range.
    Remove { start: usize, end: usize },
}
```

The shape is illustrative and *provisional*; the commitment is that one
description feeds both the sentence and the applied edit:

- **REQ-901 (provisional).** A diagnostic that offers a mechanical edit
  records it as repair actions; its help sentence is rendered from the same
  actions, so the two cannot disagree.
- **REQ-902 (provisional).** A repair-verification row applies the actions
  reported for its rejected source rather than hand-written edits, and
  re-runs the whole pipeline on the result.
- **REQ-903 (provisional).** Actions stay internal to the compiler while M1
  is frozen; exposing them through the CLI, JSON diagnostics or a language
  server needs an accepted RFC.

Prose-only guidance ("fix the spelling", "change the expected type or the
annotation") stays prose; actions cover the mechanical, position-bearing
edits where a test can apply them.

Each action carries an applicability: `Append` (adding missing closing text)
is `MachineApplicable`, while `Replace` (rewriting an expression) is
`RequiresReview`, because the type checker proves the replacement fits the
types but cannot prove the replaced expression had no side effects (a print,
a trap, a mutation). An automated applier may apply only
`MachineApplicable` actions; a `RequiresReview` action is a suggestion for a
human or agent to check.

A diagnostic carries either the complete mechanical repair or none. When a
later help step is appended to a sentence that already named an edit
(`push_help`, `append_help`, `append_then_help` with a nonempty clause),
the actions recorded so far are dropped: applying one edit alone would still
leave the program rejected, so keeping it would make the actions disagree
with the final sentence (`fn main() { print(-true + false); }` stays
prose-only). A caller that can name the whole composed repair adds the
complete set after composing the sentence.

## Scope and sequencing

Start with the end-of-file completion path in `parser/arguments.rs` and
`parser/eof.rs`, where the review rounds concentrated their findings: each
completion already knows the offset it edits and the text it asks for, so
recording an action there is local. The repair table then grows an
`actions` column that can be checked against the help. The checker-side
diagnostics follow once the shape has survived a round.

## Open question: binding-use rescans

The review32 performance note (P3-02) asked to continue removing the
repeated binding-use walks for used `main()` bindings. One pass over a
block cannot serve several bindings as the walk stands: each binding's
inferred type enters the visible scope for the bindings after it, and a
re-declaration hides only the tracked name while aliases stay. The
measured cost on the diagnostic path (release build, one block, n bindings
each read once): n=50 0.2 ms, n=100 0.7 ms, n=200 2.5 ms, n=400 10 ms —
quadratic, and paid only when a diagnostic needs it (an illegal `main`
signature or a binding type mismatch). A shared walk needs per-binding
scope snapshots or a binding-identity model, which is larger than this
proposal; it stays open with the measurement recorded.
