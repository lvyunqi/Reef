# Review record: initial design proposal

- **Date:** 2026-12-20
- **Reviewer:** external automated review, two passes, read-only, with no
  repository access
- **Subject:** first-pass review of the design outline, then second-pass
  review of [0001-initial-proposal.md](../0001-initial-proposal.md)
- **Limitation:** statements about Rattle were not verified by the reviewer
  in the first pass; the proposal cites the Rattle README at a pinned commit
  instead.

Both reviews are recorded as received, with names of tools and models removed.

## First pass: review of the outline

REVIEW

Rattle’s current README and docs could not be checked because browser access was unavailable and the network fetch required approval that failed. Treat any resemblance to Rattle as a research lead, not evidence that its design or implementation fits Reef.

1. Verdict on the strawman

Sound directions include a safe-by-default language, explicit semantics, a small first vertical slice, machine-readable diagnostics, and CI-backed conformance tests. Those are useful foundations. The proposed language name, extension, and compiler implementation are administrative choices. They do not settle the architecture.

Several claims need sharper definitions:

- “No undefined behaviour in safe code” is only meaningful after specifying the unsafe boundary, FFI rules, compiler correctness assumptions, and behavior for resource exhaustion and panics.
- “Data-race-free” requires a concurrency and memory model, including what may be shared and mutated across threads. It cannot be promised before those rules exist.
- “Overflow checked in debug” is a semantic trap. Debug and release builds should have the same observable integer behavior. Define checked arithmetic everywhere, or provide explicit checked and wrapping operations.
- “No null” usually means an option type, not the absence of absent values. Specify how optional values are represented and handled.
- “Immutability by default” needs rules for bindings, referenced objects, interior mutation, and aliasing.
- Cranelift is a plausible fast-codegen choice, but “JIT for run, AOT for build” raises questions about whether the paths produce the same program and diagnostics, which targets are supported, and how optimization affects performance. Start with one execution path and a narrow target.
- Stable diagnostic codes and a machine-readable spec are useful only if maintained as compatibility surfaces. Tests demonstrate selected cases, but do not replace a normative specification. An AI manual will drift unless generated or checked against that source.
- “General-purpose” is an aspiration, not a feature. Services and data processing also need libraries, packages, deployment, I/O, and concurrency.

2. The four-way claim

The claim that four goals cannot all be achieved is too categorical. There is no general theorem ruling out a language that is safe, readable, fast to compile, and frugal. But promising Rust-level safety and performance across general workloads, easier understanding, faster builds, and Go-like resource use is not a credible first milestone. These goals compete in implementation complexity, runtime costs, optimization time, and the constraints imposed on programmers.

A defensible public target is narrower: Reef aims for safe-by-default semantics, approachable diagnostics, and fast iteration on a defined set of workloads. It will publish measurements against named baselines and targets. It will not claim Rust-equivalent performance, Go-equivalent footprint, or faster compilation until repeatable benchmarks support those claims.

3. The first design decision

Settle the memory and aliasing model first. It determines which programs are expressible, what “safe” means, what concurrency can guarantee, and how difficult the compiler and diagnostics become.

My v0 recommendation is value semantics for ordinary data, a tracing-managed heap for general objects, and explicit mutable access rules. Keep low-level ownership and borrowing out of the initial surface syntax. Provide explicit opt-in mechanisms for arenas or foreign resources later, with a clearly marked unsafe or FFI boundary. This favors learnability and generality, while accepting runtime and footprint costs that may make some workloads slower or larger than Rust.

Do not promise “no lifetimes” as a design result before selecting a model. With ownership and borrowing, lifetime rules still exist even if inferred. A managed heap avoids most lifetime annotations but does not remove aliasing or resource-management questions.

Do not freeze the error model, generics, packages, or concurrency in v0.0.1. Choose simple provisional rules that support the slice. In particular, decide whether ordinary failures use explicit `Result`-like values or exceptions before designing broad standard-library APIs. Defer traits, advanced generics, async, user-defined effects, cross-compilation, and a package registry.

4. Staged roadmap

M0, semantic sketch, roughly 2–4 weeks for a focused team. Write a short normative core covering values, mutability, integer behavior, functions, errors, and memory. Exit when ambiguous examples have agreed answers, diagnostic conventions are documented, and CI can run parser and semantic tests. No performance claims.

M1, vertical slice, roughly 1–2 months. Support one host target, one-file programs, functions, conditionals, loops, integers, and a minimal print facility. Compile and run hello and fib in CI. Exit with compile-fail tests, deterministic outputs, and basic compile-time and binary-size measurements. Decide whether `reef run` uses the same compiled artifact path as `reef build`.

M2, useful core, roughly 2–4 additional months. Add records, tagged unions, collections, modules, and the chosen ordinary error model. Implement the selected memory strategy. Exit with a small CLI and a data-processing example, tests for safety boundaries, and benchmarks for build time, runtime, peak memory, and binary size against named baselines.

M3, systems and concurrency, roughly 4–8 additional months. Add FFI rules, package resolution, and a concurrency model only after their semantics are specified. Exit with a service example and documented target support. Measure cold and incremental builds, runtime, memory, and reproducibility on CI runners.

M4, public alpha, roughly 6–12 additional months. Stabilize core semantics, publish compatibility policy, and test representative CLI, service, and data-processing projects. Exit only when clean CI builds reproduce releases and users can upgrade with documented migration guidance.

These are rough calendar ranges for a small full-time team. A solo developer should expect substantially longer. A complete general-purpose language plus ecosystem is a multi-year effort, not a hello-world milestone.

5. Initial non-goals

No Rust-performance guarantee, compile-time proofs, macros, reflection, plugin ecosystem, package registry, multiple backends, multiple target platforms, async runtime, or stable language compatibility. Avoid claiming that “AI-first” itself is a property users can verify. Measure how reliably tools can parse diagnostics, make a change, and pass CI.

6. Top risks

1. Scope inflation. “General-purpose” can pull in every runtime and ecosystem feature. Mitigate with one target and milestone exit tests.
2. Memory-model regret. A later switch can invalidate syntax and libraries. Settle semantics before surface polish.
3. Hype outrunning evidence. “AI understands its code” and “Rust-level safety and performance” are unmeasured claims. Publish benchmark methods and safety boundaries.
4. Specification drift. JSON diagnostics, manuals, and tests can disagree. Keep one normative source and check generated or structured artifacts in CI.
5. Toolchain fragility. Cranelift or a Rust-hosted compiler may complicate targets, releases, and bootstrap. Pin dependencies, test clean CI builds, and defer self-hosting until the compiler is useful.

7. Repository governance

Protect `main`; require passing CI and review for merges, with an explicit maintainer exception policy for a one-person project. Use short RFCs for semantic changes and record accepted decisions. Before 1.0, state clearly that breaking changes are expected. CI should run formatting, compiler tests, compile-fail cases, end-to-end programs, diagnostic goldens, and reproducibility checks. Honor the owner’s constraint by running builds and tests only in CI, never on the developer machine.

## Second pass: review of the draft

A. Overall verdict

The proposal is technically coherent and worth adopting as a starting design record. It turns broad goals into concrete proposals, acknowledges trade-offs, and avoids promising measured performance before there is evidence. It is not yet a sound implementation plan: the memory and aliasing rules, some tool requirements, and the M1 target and execution paths need decisions before the specification and vertical slice can be written.

B. Errors and inconsistencies

- Section 4.1 recommends unique ownership and shared references but leaves mutation through shared references unresolved. It also says borrowing is limited to cases checkable without lifetime annotations, without defining how that restriction works in function calls or return values.
- Section 4.6 says only one execution path is exposed per milestone until both pass the same suite. M1 then requires the suite to run through both JIT and AOT. Clarify whether both paths are exposed in M1 or whether this is a later exit criterion.
- Section 5 describes M1 as one host target, then requires hello and fib to pass on Linux and Windows. State whether Windows is part of M1 and give a criterion for adding it.
- Section 5 says the memory model is implemented in M2, while section 4.1 defers the concurrency model and section 5 puts its “memory model” in M3. Clarify whether M3 means the concurrency memory model.
- Section 6 calls for differential tests across “every build mode,” but the draft defines no build modes beyond JIT and AOT. Define the modes or narrow the requirement.
- Section 2’s Rattle claims are not supported by a pinned source in the references, which point to `main`. The draft says those claims were checked separately, but readers cannot reproduce that check from this document.

C. Missing or underspecified decisions

- For M0 and M1, specify ownership transfer, parameter and return behavior, mutation, shared-reference rules, and destruction. These determine which ordinary programs the proposed memory model can express.
- Define the safety boundary, including traps, resource exhaustion, and what the language guarantees around foreign code. Without this, the safety goal has no precise scope.
- Decide whether effects are part of the language or tool contract. REQ-006 requires reporting them, but the draft defines no effect system or effect vocabulary.
- Define the minimum M1 program semantics for integer types, recursion, `print`, and trap reporting. The current syntax example and feature list do not settle this.

D. Roadmap and requirements review

The milestone structure is useful, but some exit criteria do not match the requirements. M0 asks for tests that can be type-checked by hand while REQ-005 requires executable tests for each requirement. M1’s JIT/AOT and target criteria need the clarifications above.

REQ-001 should require every grammar production to link to its normative definition. Requiring every construct to link to the diagnostic catalog is unclear because valid constructs need not have diagnostics. REQ-003 is testable for selected suites, but running a suite in each mode cannot prove that optimizations never change any program’s behavior. Phrase that as the normative rule, with tests as evidence. REQ-004 should define the controlled inputs and environment covered by determinism. REQ-005 should allow explicit gaps for rules without practical executable tests, rather than implying every normative statement is testable. REQ-006 needs a defined effect model or should drop “effect.” REQ-007’s link and example checks do not verify that the guide’s explanations match the specification.

REQ-002 is implementable if “stable” means diagnostic identifiers remain compatible under a stated policy. The draft should say what that policy is.

E. Writing quality

The tone is mostly plain and declarative. Section 1’s claim that agents “now write a large share of software” is broad and unsupported here. Section 2 contains several detailed Rattle claims that are hard to audit from the unpinned references. Consider shortening that section to the specific ideas Reef uses and citing a fixed source. Section 4.1 repeats the unresolved borrowing and mutation problem across the recommendation and its trade-off; consolidate those passages once the rules are decided.
