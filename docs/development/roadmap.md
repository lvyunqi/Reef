# Reef delivery plan

**Proposed sequence.** This is a planning document. Changes to language
semantics, public tooling and compatibility follow the
[RFC process](../rfcs/README.md). The [frozen specification](../spec/README.md)
defines M1. The estimates, early M0 assumptions and second-host target in
[design 0001](../design/0001-initial-proposal.md) predate that freeze.

## M1. Establish the baseline

The current compiler has one path from a single file to a Linux x86-64
executable. Keep the [implementation guide](README.md) and
[conformance table](../spec/conformance.md) connected to that path.

| Order | Work | Completion evidence |
| --- | --- | --- |
| 1 | Audit reported diagnostic cases against `REQ-071` and `REQ-072`. Start with nested operators, repeated missing closers, function tails and conditions. | Each confirmed defect has a minimal reproducer, a nearby control, text and JSON coverage and a checked repair. |
| 2 | Track coverage exceptions and supported targets. | Each rule maps to a concrete test or an explained gap. Keep unsupported hosts, link-time variation and the unreachable `E1108` visible. |
| 3 | Establish separate Rust and Reef build measurements. | Preserve run links, inputs, cold and unchanged results, disk use and known noise sources using the [measurement plan](builds.md). |
| 4 | Check the guide against fixtures and capture a repeatable task set. | A reviewer can trace each sample, diagnostic and result to the relevant CI evidence. |

Record open gaps explicitly at milestone review: the current M1 record is
[the M1 milestone review](m1-review.md). Propose Windows separately
after specifying the object format, calling convention, linker, trap output,
path behavior, cleanup and CI matrix. Compiling the Rust front end for
Windows alone does not deliver a Windows Reef backend.

## M2. Build a useful library and client

See the [integrated design](../design/0004-m2-library-and-client.md),
[draft acceptance contract](../rfcs/0008-m2-library-and-client.md) and
[implementation and evidence plan](m2-delivery.md). The scalar comparison
runs on M1. The proposed M2 edition and its tools await decisions.

Use the quantity parser in [design 0002](../design/0002-language-and-tooling.md)
as the shared workload. Develop each row as a reviewable change after its
decision. Advance when the listed program or counterexample is exercised.

| Order | Design decision | Implementation and acceptance case |
| --- | --- | --- |
| 1 | Value layout, records, closed variants, pattern matching | Construct and inspect a record. Diagnose a missing branch when a variant is added. |
| 2 | Moves, borrowing, destruction and allocation failure | Accept a scoped read. Reject use after move, a view that escapes and mutation during a live read. Check destruction on ordinary exits. |
| 3 | Typed failure, propagation and generic bounds | Handle a fallible call, reject a discarded result and show cleanup on early return. Compare a concrete implementation with a generic one. |
| 4 | Strings, bytes, slices and collections | Parse empty, malformed, long and boundary inputs. Define byte offsets, character boundaries and bounds failures before exposing indexing. |
| 5 | Modules, visibility and interface summaries | Split the parser from its client. Reject a cycle and private access. Compare clean and incremental results after a public edit and a private edit. |
| 6 | Tool schema, formatter, check-only path and test discovery | A client can inspect an exported signature and diagnose an incomplete edit without linking. Formatting twice yields the same source. The test runner identifies a failing case consistently. |

For the exit demonstration, the parser library and a client process a fixed data
set with expected results for valid and invalid input. Review rebuild costs,
diagnostic quality and ownership rules together. Keep AOT as the reference.
Consider a second execution path only after timing a real bottleneck and
defining differential tests for output, traps, evaluation order and status.

## M3. Packages and services

1. Specify manifests, pinned dependency resolution and an offline build
   from locked inputs. Exercise missing packages, version conflicts and
   dependency cycles. A clean CI worker can rebuild the same dependency graph.
2. Define library interfaces for files, time, networking and processes.
   Document resource ownership, partial operations, cancellation and error
   domains. Use an isolated fixture with an interrupted read and failed write.
3. Decide the foreign boundary, ABI and invalidation rules for externally
   supplied libraries. Document which guarantees depend on the foreign
   caller. Test a callback and an incompatible library version.
4. Specify task lifetimes, transfer of ownership, synchronization and
   cancellation. Exercise a bounded local service under concurrent requests
   and shutdown. Include a rejected shared mutation and evidence that
   resources are released.

For the exit demonstration, a service consumes the M2 library as a locked package.
Run the service against a deterministic client in CI and report throughput,
tail latency, memory, binary size and build costs on the same runner class.

## M4. Prepare a public alpha

Publish the supported host matrix, versioned tool schemas, library scope,
trust assumptions, known gaps and a migration guide. Exercise a real
downstream upgrade. Build release artifacts from an annotated tag in CI,
record the toolchain and provenance, compare independent clean builds and
explain any differing bytes. Follow [governance](../../GOVERNANCE.md) for
release decisions. Keep experimental proof tools, new backends and
self-hosting on independent proposals with their own resource budgets.

## Measure whether agents can use the language

These are proposed evaluation tasks. Existing fixtures supply examples.
The repository has no automated agent benchmark yet.

| Task | Input | Success criterion |
| --- | --- | --- |
| Implement | A written function contract and boundaries | Public and held-out cases pass with the requested interface |
| Repair | An initializer mismatch or nested condition with an expected result | The original error is gone and unrelated output is preserved |
| Explain | [order.rf](../../compiler/tests/fixtures/order.rf) and [div_zero.rf](../../compiler/tests/fixtures/div_zero.rf) | Predict output order, trap location where applicable and status. Cite the controlling rule. |
| Modify across modules, after M2 | Add a failure variant in the parser library | Identify all affected callers, handle the new case and preserve other behavior |

Compare the same fixed tasks with the previous guide and the proposed guide
on one compiler revision. Hold the agent configuration, context budget,
tools, time allowance and hidden tests constant. Use fresh sessions and
alternate the order. Record attempts, first-pass successes, final successes,
repair rounds, context consumed and timeouts. Count timeouts as failures.
Review edits for removed checks and changed requirements. Report raw counts
and repeated trials, including regressions by task. A guide experiment
supports a claim about that guide on those tasks only.
