# Developing Reef

This guide connects the [contribution rules](../../CONTRIBUTING.md) to
compiler work. [Governance](../../GOVERNANCE.md) controls decisions, reviews
and releases. The [delivery plan](roadmap.md) proposes future work. The
[build guide](builds.md) describes the current CI configuration, and
the [complexity baseline](complexity.md) records source size and function
lengths. The [M1 milestone review](m1-review.md) records the baseline, its
completion evidence and the open gaps.

The [source navigation index](navigation.md) maps a change to the files
and tests that own it.

## Start with a small, observable change

Write down the smallest input that distinguishes the intended behavior
from the current one. Describe the result a user can observe, including
the output file, streams and status when appropriate. Link the affected
specification chapter, requirement, tests and any accepted RFC.

| Kind of work | Decision path | Evidence to include |
| --- | --- | --- |
| Existing rule implemented incorrectly | Bug report when needed, then a focused fix | Failing input, nearby passing case and regression test |
| New rule, changed specification, CLI or public output | Issue and [RFC](../rfcs/README.md) with alternatives, migration and examples | Recorded decision, specification changes, implementation and conformance mapping |
| Internal refactor | Normal review, approved issue for significant work | Before and after behavior on the same fixtures |
| Build or performance change | Normal review for internal tooling, RFC for a public interface | Same workload, revision, toolchain and runner class with resource measurements |
| Documentation | Normal review for explanatory text | Links to rules, real examples and the decision record |

If two reasonable implementations disagree about an observable result,
describe both outcomes. Check whether the specification already chooses one.
Route a change to that choice through the RFC process before implementation.

## Follow a program through the compiler

| Stage | Implementation | What to preserve |
| --- | --- | --- |
| Invocation and input | [main.rs](../../compiler/src/main.rs), [driver.rs](../../compiler/src/driver.rs) | Usage and path checks precede reading. Source checking precedes backend selection. |
| Source positions and tokens | [lexer.rs](../../compiler/src/lexer.rs) | Literal limits, line endings, character columns and the end-of-input position |
| Syntax | [parser/mod.rs](../../compiler/src/parser/mod.rs), [ast.rs](../../compiler/src/ast.rs) | Precedence, statement and tail context, delimiters, nesting and source locations |
| Names, types and control flow | [sema/mod.rs](../../compiler/src/sema/mod.rs), [hir.rs](../../compiler/src/hir.rs) | Scope, expected type, reachable exits and typed lowering. Preserve locations needed by traps. |
| Object generation | [codegen.rs](../../compiler/src/codegen.rs) | Evaluation order, short circuiting, checked arithmetic, output bytes and target-specific calling conventions |
| Linking and replacement | [link.rs](../../compiler/src/link.rs) | Validate the linked file before replacement. Preserve old output on failure and account for temporary files. |
| Error reporting across stages | [diag.rs](../../compiler/src/diag.rs), [driver.rs](../../compiler/src/driver.rs) | Stable code, correct source position, useful help, text and JSON parity, separate driver errors |

Fix the earliest stage that has enough information to make the decision.
For example, the parser can identify parentheses. The type checker can tell
whether the enclosing condition needs a boolean. The renderer should receive
the decision once for both formats.

## Pick tests that can expose the defect

| Observable behavior | Test location | Include |
| --- | --- | --- |
| Internal invariant | Unit tests in the relevant module | Direct checks of the parsed tree, HIR, emitted order or cleanup path |
| Rejected source | [diagnostics.rs](../../compiler/tests/diagnostics.rs) | Exact code and position, both renderings and a valid repair in the same context |
| Build contract | [cli.rs](../../compiler/tests/cli.rs) | Exit status, streams, failure order, output bytes, permissions and cleanup where relevant |
| Running program | [e2e.rs](../../compiler/tests/e2e.rs) and [fixtures](../../compiler/tests/fixtures/) | Compile, link and execute. Check output, status, side effects and trap position. |
| Rule coverage | [Conformance table](../spec/conformance.md) | Name a real test that exercises the rule. For an uncovered case record scope, reason and a way to close it. |

Exercise the last valid and first invalid input at a limit. For a changed
failure path, keep one earlier failure and one later failure in the same
case to check which wins. Never update a golden file solely because the
implementation changed. Review the changed text against the rule.

### Example review of diagnostic help

For [`REQ-072`](../spec/diagnostics.md), take an undefined name nested in
an integer addition used as a condition. A declaration can satisfy the
addition while leaving a non-boolean condition. Include the original
input, a case where the addition is an integer return value, and the
suggested repairs. Check the source position and ensure each repair
type-checks in its own context. If the repair changes effects, document
which intent it assumes. This tests more than recognizing `E1001`.

## Handoff, review and release

1. Describe the task, expected behavior and boundaries in the issue or
   [pull request](../../.github/PULL_REQUEST_TEMPLATE.md). For agent-assisted
   work the human submitter explains the patch, reviews generated changes
   and discloses material assistance under the contribution rules.
2. Keep the implementation, tests and documentation synchronized. Follow
   the RFC decision for specification changes. Record user-visible changes,
   compatibility impact and migration in the [changelog](../../CHANGELOG.md).
3. Review the [workflow](../../.github/workflows/ci.yml) results at the
   current pull request head. Read `repo-checks` for repository conventions
   and `compiler` for formatting and the locked test suite. Record failures,
   skips, untested hosts and remaining risks. Refresh the evidence after
   any new commit. Build and test evidence comes only from CI.
4. Resolve review threads, follow the configured required checks and
   approval rules, then squash merge. Confirm the resulting `main` revision
   before recording a milestone result.
5. For a release, select the reviewed commit on `main`, assemble notes
   from the changelog and follow the annotated tag and CI artifact rules
   in [governance](../../GOVERNANCE.md). A release pipeline and compatibility
   guarantees remain future delivery work.

For a regression, identify the last passing and first failing revisions
on the same workload. Preserve the failing case. Fix or revert the relevant
change through review, repeat the affected CI checks and record any impact
on published behavior. Use [private reporting](../../SECURITY.md) for
security concerns.
