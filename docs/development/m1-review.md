# M1 milestone review

This page records the M1 baseline at the revision it names, as the
[delivery plan](roadmap.md) requires: each M1 order is checked against its
completion evidence, and the open gaps are listed explicitly. It records
state, not new decisions. Behavior and rule text remain in the
[specification](../spec/README.md) and the
[conformance table](../spec/conformance.md); this page only points at them.

## Baseline

- Repository `lvyunqi/Reef`, branch `main`.
- Reviewed revision: `f2ae8dff1b2fedae827d094dd7676e5e62390866`
  (PR #180, "docs: add a traceable task set to the M1 guide").
- Scope: M1 as frozen in the [specification index](../spec/README.md). M2 work
  in the delivery plan is proposal only and is not part of this review.
- Evidence rule: a claim below cites a test that runs in the `compiler` job
  of the [CI workflow](../../.github/workflows/ci.yml), a conformance row, or
  a repository check in the `repo-checks` job. Local run output is not
  cited. A green run is named by its run or job link; this page records no
  such link, so it makes no statement about the current CI result of the
  reviewed revision. Check the run for the exact revision instead of
  trusting this page.

## M1 orders against their completion evidence

| Order | Completion evidence required | Where that evidence lives |
| --- | --- | --- |
| 1. Audit reported diagnostic cases against `REQ-071` and `REQ-072` | Each confirmed defect has a minimal reproducer, a nearby control, text and JSON coverage and a checked repair | The diagnostic corpus in [diagnostics.rs](../../compiler/tests/diagnostics.rs) plus the sema and parser cases named by [conformance](../spec/conformance.md) rows `REQ-031`, `REQ-032`, `REQ-071`, `REQ-072`. The corpus has no control or repair field, so a repaired program is checked where a test builds one; the corpus proves the first diagnostic, not that every confirmed defect carries all four forms |
| 2. Track coverage exceptions and supported targets | Each rule maps to a concrete test or an explained gap; unsupported hosts, link-time variation and `E1108` stay visible | [Conformance](../spec/conformance.md) maps all 78 rules and its "Gaps" section explains the four exceptions |
| 3. Establish separate Rust and Reef build measurements | Run links, inputs, cold and unchanged results, disk use and known noise sources | The `compiler` job's Rust build summary and the [Reef AOT measurement](builds.md). Cold and unchanged builds are compared only on a manual run; ordinary push and pull-request runs record one cache state. The run and artifact remain the record |
| 4. Check the guide against fixtures and capture a repeatable task set | A reviewer can trace each sample, diagnostic and result to the relevant CI evidence | The [guide's task set](../guide.md) and the `repo-checks` validation in [check_repo.py](../../scripts/check_repo.py). The check proves that each row has the four-cell shape, that each named fixture and `#[test]` exists, that each row's expected bytes equal one of the literals the named test asserts for that fixture's own loader result, and that each `No stdout` row names a test that loads its fixture; it reads source text only, so whether those tests exercise the rules they cite, and the repair step of the diagnostic row, are checked by reading the tests |

Each order's evidence is produced by CI on every change, so the review does
not rest on a one-time manual check: breaking a fixture, a test name or a
listed expected value fails `repo-checks`; breaking behavior fails the
`compiler` job's suites.

## Open gaps

These are the known gaps at this revision. They are deliberate limits or
unverified areas, not accepted defects; each states what is missing and how
it is kept visible.

| Gap | What is not verified | How it stays visible |
| --- | --- | --- |
| Hosts other than Linux x86-64 | No Reef backend, no end-to-end run, and the non-Unix `REQ-081` same-file branch is never executed | [Conformance](../spec/conformance.md) gap rows for `REQ-083` and `REQ-081`; the driver reports an unsupported-host error on such hosts |
| Link-time determinism | Final ELF bytes depend on the system linker and may embed timestamps; the object comparison also fixes the target ISA and the input path, so a different CPU or input path is outside the claim | [Conformance](../spec/conformance.md) `REQ-088` gap row; only the object bytes are compared, in `codegen::tests::the_object_is_identical_for_identical_source` and `tests/e2e.rs::req_088_object_bytes_are_identical_across_processes`, both with one input path on one host |
| `E1108` | Unreachable in M1 because every expression is `Int`, `Bool` or unit, and a unit `print` argument is `E1105` first | [Conformance](../spec/conformance.md) gap row; the code stays registered for future types |
| Reef build measurement is observational | No performance threshold, no regression gate, no comparison across runner images | [build guide](builds.md) "Limits of these numbers"; the step records numbers and fails only on behavior |
| Report evidence is not maintained by a tool | No check validates every gap explanation, the provenance of each cited source, or the conclusions drawn here | `repo-checks` resolves documentation links, checks the guide's requirement references, and validates the guide's task set; a stale gap paragraph or a wrong conclusion is caught in review |
| Sources outside the repository | Nothing; the review cites only tracked files and CI runs | The conformance check requires every rule's evidence to name a test that exists |

## Traceability floor at this revision

`repo-checks` validates the guide's task set: at least eight rows, every
row in the four-cell shape, every named fixture present, every named `#[test]`
declared in the named file, and every row's expected bytes equal to one of the
literals that test asserts for that fixture's loader result. A row that
starts its expected column with `No stdout` makes no byte claim; it is
checked for the fixture and the test, and its test must load that fixture.
The diagnostic corpus count is asserted in
`tests/diagnostics.rs::every_registered_code_is_exercised`, so adding or
removing a case without updating the count fails the job.

## What this review does not claim

- It does not claim M1 is feature-complete relative to M2 or the design
  documents; those remain proposals in the [delivery plan](roadmap.md) and
  [design index](../design/README.md).
- It does not re-decide any rule; a conflict between this page and the
  specification is a documentation defect, and the specification wins.
- It does not make a performance claim; the measurements are observations on
  one runner class.
