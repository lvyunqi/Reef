# Reef: initial design proposal

> This draft predates the [frozen M1 specification](../spec/README.md).
> The `REQ` numbers below belong to this proposal alone. For current host
> support and commands see the [M1 CLI](../spec/cli.md). For the proposed
> order of work after the freeze see the [delivery plan](../development/roadmap.md).

- **Document:** 0001
- **Status:** Draft for review
- **Author:** Reef maintainers
- **Created:** 2026-12-20
- **Adopting RFC:** none yet
- **Review input:** two independent review passes by an external automated
  reviewer on 2026-12-20: a first-pass review of the outline and a
  second-pass review of this draft. Both reviewed the text supplied to them
  and had no repository access. Their findings are reflected in sections 1.1,
  2, 4, 5, 6, and 8.

## 1. Purpose and goals

Reef is a general-purpose programming language and toolchain. Its primary
users are AI coding agents acting for people. The project starts from a
premise: an increasing share of code is drafted by agents, and the cost of a
wrong program is paid by whoever has to understand, test, and maintain it
later.

The order of priorities is:

1. **Understandable by agents.** An agent can read the specification, know
   the behavior of a construct without guessing, write code that conforms,
   diagnose a failure from compiler output, and show the fix with a test.
2. **Understandable by people.** A person can review what the agent wrote
   without holding the whole program in their head.
3. **General.** The language must be able to express ordinary programs:
   command-line tools, data processing, network services, and libraries.
4. **Safe and fast.** Memory safety and data-race freedom by default, with
   performance in the same class as established systems languages on measured
   workloads.

Priorities 1 and 2 are requirements on the language and its tools, not a
claim that an agent is infallible: small rules with defined outcomes,
diagnostic output that states the cause and the remedy, a specification that
is checked against tests, and a test harness an agent can run and interpret
without human help.

### 1.1 What "AI-first" means concretely

An AI-first language is one where the cost of an agent getting it wrong, and
the cost of detecting that it got it wrong, are both low. The following are
requirements on the project, not properties that follow from the name.

| ID | Requirement | How it is verified |
| --- | --- | --- |
| REQ-001 | Every grammar production links to a normative definition in the specification. Every diagnostic links to the construct or rule it concerns. A construct with no definition is a defect. | Specification coverage report generated in CI; a missing definition fails the build. |
| REQ-002 | Every diagnostic has an identifier, a message, a source span, and a short explanation with at least one remedy. Diagnostics are available in a machine-readable form. Identifiers are stable: once assigned, an identifier is never reused for a different condition and its meaning changes only with a release note. The machine-readable schema follows the release's compatibility policy. | Golden tests for each diagnostic; JSON schema test; a check that no identifier was removed or redefined without a changelog entry. |
| REQ-003 | The meaning of a program does not depend on optimization level. Checked arithmetic and bounds checks behave the same in every build mode. Optimizations may not change observable behavior. | Normative rule; evidence is the conformance suite passing at every supported optimization level and, once both execution paths exist, through both JIT and AOT. Passing tests is evidence for the covered programs, not a proof for all programs. |
| REQ-004 | Compilation is deterministic given the declared inputs: source tree, compiler version, target triple, and dependency lockfile. Undeclared environment variables, the clock, and random seeds do not affect output, and output does not embed absolute workspace paths. | Two clean CI builds of the same commit compared byte for byte. |
| REQ-005 | Each normative requirement has at least one executable test where a test is practical. A requirement without an executable test is listed in a gap report with a reason and a review criterion. | Coverage report generated in CI; a requirement that is neither tested nor listed as a gap fails the build. |
| REQ-006 | The toolchain can report the inferred type of an expression and the reason a program was rejected, in the same structured form used by diagnostics. | Tool contract tests against the structured output schema. |
| REQ-007 | The repository ships an agent-facing guide organized by requirement identifier. Every code example in it compiles and runs in CI, and every identifier it cites exists. | Example build and link checks in CI; equivalence of the guide's prose to the specification is checked in review. |

These requirements define the priority. A claim that Reef is "easier for AI"
is accepted only with evidence from a named task set and a named baseline,
for example a fixed suite of repair or implementation tasks with pass rates
and step counts.

### 1.2 What Reef is not trying to be

- It is not a theorem prover. The first versions do not require or check
  mathematical proofs. Rattle is studied for its direction and its
  agent-facing documentation, not copied.
- It is not a superset of any existing language, and source compatibility
  with Rust, Go, or another language is not a goal.
- It is not a promise to beat Rust, Go, or any language on every axis at
  every milestone. Targets are stated per milestone and measured on named
  workloads.

## 2. Learning from Rattle

Rattle is a public research preview from Anthropic (December 2026). Its
README, as of commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`, describes a
Rust-like, dependently typed language whose contracts are written in the AnTT
proof assistant; it states that the project is not maintained, not security
audited, and not for production, that it supports x86-64 Linux, and that
making contracts legible to human readers is an open question.

Reef takes three things from it, each with a different weight:

- **The agent-facing surface is part of the product.** Rattle publishes
  skills that tell an agent how to work with the language. Reef treats an
  agent guide checked against the specification as a deliverable (REQ-007).
- **Correctness claims are precise.** Rattle states its assumptions and
  trusted base. Reef states its safety boundary (section 4.8) and does not
  make claims it has not measured.
- **Contracts are valuable later.** Preconditions and postconditions on
  functions are a candidate feature for checked interfaces. Reef does not
  adopt dependent types or a proof assistant in the initial design; the cost
  in compiler complexity, build time, and learning surface is too high for
  the first milestones.

## 3. Design principles

**P1. One meaning.** A program has one defined meaning, independent of
optimization level, host endianness, or unspecified evaluation order. Where
the order of evaluation is observable, the specification fixes it.

**P2. Errors are values unless they are bugs.** Expected failures (a missing
file, a parse error, a failed network call) are values that the type system
forces the caller to handle. Bugs (a violated precondition, arithmetic
overflow on a checked operation) stop the program with a defined trap and a
diagnostic, unless the programmer chose a checked or wrapping operation.

**P3. Explicit over implicit.** No implicit numeric conversions, no implicit
nullability, no implicit truthiness. Conversion and unwrapping are written in
the source, so a reader sees them.

**P4. Small orthogonal rules.** A construct that can be expressed by two
rules should not add a third. Generality comes from a few composable
mechanisms, not from many special cases.

**P5. The specification is executable.** Every normative rule is paired with
tests where a test is practical, and the test suite is the evidence that the
implementation follows the specification.

**P6. Honest claims.** No performance, safety, or productivity number is
published without a named baseline, a method, and a reproducible CI job.

## 4. The open design questions

The following decisions shape everything else. This document recommends an
answer for each and states the trade-off. They are the agenda for review;
none is adopted until an RFC accepts it.

### 4.1 Memory and aliasing model (the first decision)

Options:

1. **Ownership and borrowing with inferred lifetimes.** Rust-like guarantees
   at Rust-like complexity. Lifetimes may be inferred, but the concepts and
   the annotation surface remain.
2. **Managed heap (tracing garbage collector).** Simple for programmers and
   agents; rules for mutability and aliasing still needed. Runtime cost and
   footprint are significant for systems workloads.
3. **Value semantics with explicit shared references and opt-in low-level
   control.** Ordinary data is copied or moved by value. Sharing is explicit
   and reference-counted. Unique ownership gives in-place mutation and
   deterministic destruction. Arenas and foreign memory are explicit opt-ins
   behind a marked boundary.

**Recommendation: option 3, provisionally.** Its intended shape:

- A binding owns its value. Assigning or passing a non-copyable value moves
  it, and the old binding can no longer be used.
- Mutation requires unique access. A shared handle gives read access;
  mutation through a shared handle is either rejected or requires an explicit
  cell or synchronization primitive.
- References that do not need lifetime annotations are allowed where the
  compiler can establish validity locally. The exact rule for calls and
  return values is an open sub-question, not settled by this document.
- Destruction is deterministic. Manual memory is confined to a marked unsafe
  or foreign boundary.

The memory-model RFC must answer, before M0 exits: ownership transfer,
parameter and return behavior for borrowed values, mutation through shared
handles, and destruction order. Trade-off: this gives up some zero-cost
abstractions that Rust permits and makes some data structures require a
shared handle. In exchange it keeps deterministic destruction, which matters
for files, sockets, and other resources, and avoids exposing lifetime syntax
to the agent and to human reviewers.

Concurrency follows from the same model: shared data is read-only unless
synchronized; mutable state is either unique to one task or passed by
message. The concurrency model itself is deferred (section 8).

### 4.2 Error handling

Options: exceptions, checked exceptions, or explicit result values.

**Recommendation: explicit result values with language support for
propagation (`?`-style) and exhaustive handling.** Expected failures are
values in the return type. The type system checks that a caller handles or
explicitly propagates every failure. Bugs trap.

Trade-off: return types carry failure information, which is verbose without
propagation syntax and becomes noisy in code that cannot fail. The propagation
operator and the type of the error set are the parts most likely to be
misused by an agent, so their diagnostics need care.

### 4.3 Arithmetic

Options: checked everywhere; wrapping everywhere; mode-dependent.

**Recommendation: checked arithmetic everywhere by default, with explicit
wrapping and saturating operators.** Overflow of `+`, `-`, `*`, and negation
traps in every build mode. Unchecked or wrapping operations are written with
distinct syntax or distinct operators, never selected by a build flag.

Trade-off: some hot loops pay for checks unless the compiler proves them
redundant. This is accepted: mode-dependent semantics is a recurring source
of defects, and it is exactly what an agent cannot see when reading code.

### 4.4 Generics and abstraction

Options: monomorphized generics with interfaces; type classes; dynamic
dispatch only; no generics.

**Recommendation: parametric generics over types with explicit interface
bounds, monomorphized by default.** No operator overloading by user types in
the first version; no macros; no traits with associated types until a
concrete need is recorded. Dynamic dispatch through an explicit trait-object
equivalent is deferred.

Trade-off: less expressive than Rust or Haskell at first. The gain is a small
set of rules an agent can hold in context, and fast monomorphized code.

### 4.5 Modules and packages

**Recommendation: a package is a directory with a manifest; modules are
files; visibility is explicit (private by default).** One canonical
directory layout. A package registry is out of scope; local path
dependencies and git dependencies with pinned revisions are enough for early
work. The manifest format is specified and versioned.

### 4.6 Compile pipeline and backend

**Recommendation: a Rust-hosted compiler for the bootstrap period, with a
defined typed IR and Cranelift as the code generator.** Cranelift is a
retargetable code generator with a JIT interface and an object file emission
path. The JIT is intended for fast iteration; AOT builds emit object files
linked by the platform linker.

The concern raised in review is real: two execution paths can diverge. The
JIT and AOT paths MUST share the front end, type checker, and IR lowering,
and the conformance suite MUST run on both before both are exposed. M1
exposes one path only: AOT through `reef build`. The JIT path through
`reef run` is added in M2, and only after the same suite passes on both.

Alternatives considered: LLVM (better peak optimization, slower compile
times, large dependency); a self-hosted backend (long-term goal, not a
bootstrap choice); an interpreter only (insufficient for the performance
goal). The backend is behind an internal interface so that a later verified
or self-hosted backend can replace it.

Build modes are the optimization levels the compiler offers (`--opt-level`
values); they change code quality only, never program meaning (REQ-003).
Execution paths are JIT and AOT; they must produce the same observable
behavior.

Self-hosting is a long-term goal, not a milestone requirement.

### 4.7 Surface syntax (provisional)

Braces, type after the binding name, expressions with values, semicolons
optional at statement ends, no macros, no implicit conversions. Keywords and
operators are ASCII; identifiers allow Unicode letters. A first sketch:

```
fn fib(n: Int) -> Int {
    if n < 2 { return n }
    fib(n - 1) + fib(n - 2)
}
```

The syntax is the least important decision at this stage and the easiest to
change before code exists. It is recorded here only so that examples in
discussions have a common shape.

### 4.8 Safety boundary and traps

"Safe code has no undefined behavior" is a claim about a defined boundary.
The boundary is part of the M0 specification and has this intended shape:

- A program accepted by the compiler contains no undefined behavior unless
  it uses a marked unsafe or foreign interface, and the obligations of those
  interfaces are documented.
- A runtime failure that the type system cannot exclude (arithmetic
  overflow on a checked operation, division by zero, an out-of-bounds
  index) is a defined trap: the program stops and reports the location and
  cause. A trap is not undefined behavior.
- Resource exhaustion (call stack exhaustion, allocation failure) aborts the
  program in a defined way. It is not a memory-safety violation.
- Foreign code is outside the guarantee. Calling it is an explicit boundary
  with stated obligations.

Effects are not part of the language in the initial design: the toolchain
does not track or report side effects, and REQ-006 covers types and
rejection reasons only. An effect system would need its own RFC.

## 5. Development roadmap

Milestones are sequential. Each has exit criteria checked in CI; a milestone
is complete when its criteria pass on `main`. Time ranges are rough calendar
estimates for a small full-time team; one person working part time should
expect substantially longer.

### M0. Specification sketch and decision record

Write short normative text for values, mutability, integer behavior,
functions, and errors; accept the memory-model RFC (section 4.1); define the
diagnostic format, identifier scheme, and safety boundary.

Exit criteria: the examples in the text that were ambiguous have agreed
answers; the JSON diagnostic schema is fixed and validated in CI; the
repository checks run in CI; every requirement in the text is either paired
with an executable test or listed in the gap report. No performance claims.

### M1. Vertical slice

One host target first: Linux x86-64. One-file programs: functions, `if`,
`while`, `loop`, integer arithmetic, recursion, `print`. A single execution
path: AOT through `reef build`. Compile-fail tests and diagnostic goldens
exist. The same suite then runs on Windows x86-64 in CI; Windows is the
second M1 target and completes M1.

Exit criteria: hello and fib built by `reef build` run in CI on Linux x86-64,
then on Windows x86-64; first measurements of compile time and binary size
are published with method.

### M2. Useful core

Records, tagged unions, arrays, slices, strings, modules, the error model,
generics with interface bounds. The ownership and shared-reference rules from
the memory-model RFC are implemented. `reef run` through the JIT is added
once both paths pass the same conformance suite.

Exit criteria: a small CLI tool and a data-processing example are written in
Reef and pass in CI; benchmarks for build time, run time, peak memory, and
binary size against named baselines on named workloads; JIT and AOT results
agree on the conformance suite.

### M3. Systems surface and concurrency

Foreign function boundary with written rules; packages with manifests and
pinned dependencies; a concurrency model and the memory model that defines
data-race freedom for it; standard library for files, networking, and
process control.

Exit criteria: a network service example passes in CI; cold and incremental
build times, runtime, memory, and reproducibility are measured on CI runners;
target support is documented.

### M4. Public alpha

Core semantics frozen for an alpha compatibility policy; upgrade guide;
release artifacts reproduced by CI from tags; representative third-party
programs ported.

Exit criteria: clean CI builds reproduce releases; users can upgrade with
documented migration; the safety boundary and threat model are published.

A complete general-purpose language with an ecosystem is a multi-year effort.
M1 is the first point at which performance numbers mean anything.

## 6. Verification strategy

- **Specification tests.** Each REQ identifier maps to tests that name it,
  or to an entry in the gap report. CI fails on a requirement that is
  neither tested nor listed (REQ-005).
- **Compile-fail tests.** Programs that must be rejected, each with the
  expected diagnostic identifier and span.
- **Diagnostic goldens.** Exact output, including the machine-readable form,
  for every diagnostic.
- **Differential tests.** The conformance suite runs at every supported
  optimization level, and through both execution paths once both are
  exposed, with identical observable results (REQ-003).
- **Reproducible builds.** Two clean CI builds of the same commit with the
  declared inputs compared byte for byte (REQ-004).
- **Benchmarks.** Each performance claim names the workload, the baseline
  (version and flags), the machine class, and the method. Results are
  published from CI, not from a developer machine.
- **Agent evaluation.** A fixed task set (implement, repair, explain) with a
  pass-rate metric and a baseline model or agent; used to test the AI-first
  claims rather than assert them.

## 7. Repository and process

Work is done through pull requests into `main`. Language and toolchain
changes go through the RFC process in [docs/rfcs](../rfcs/README.md).
Builds and tests run only in GitHub Actions; no contributor or maintainer is
asked to compile locally to verify a change. Before 1.0.0 the language is
unstable. See [GOVERNANCE.md](../../GOVERNANCE.md) and
[CONTRIBUTING.md](../../CONTRIBUTING.md).

## 8. Non-goals for the first milestones

Dependent types, a proof assistant, machine-checked proofs of compiler
correctness, macros, reflection, a plugin system, a package registry,
multiple codegen backends, an effect system, async syntax and a runtime,
cross-compilation to non-host targets, stable language compatibility, and
any published claim of Rust-equivalent performance or Go-equivalent
footprint. A self-hosted compiler is a long-term goal, not an M1 to M4
requirement.

## 9. Risks and mitigations

| Risk | Why it matters | Mitigation |
| --- | --- | --- |
| Scope inflation | "General-purpose" can pull in every feature and runtime. | Milestone exit criteria; non-goals list; each addition needs an accepted RFC. |
| Memory-model regret | Changing the model later invalidates syntax and libraries. | Decide it first, provisionally, with a written rule set; supersede only by RFC with a migration note. |
| Hype outrunning evidence | "AI understands its code" and "Rust-level performance" are unmeasured claims. | Every claim names baseline, method, and CI job; the AI-first definition in section 1.1 is the checklist. |
| Specification drift | Diagnostics, guides, and tests can disagree with the specification. | One normative source; generated or checked artifacts; REQ-005 coverage gate. |
| Toolchain fragility | A young code generator or self-hosted compiler can block work. | Pin dependencies; keep the backend behind an interface; defer self-hosting. |
| Benchmark environment | CI runner performance varies and is not a developer machine. | Report hardware class and variance; compare like for like; do not mix CI and local numbers. |

## 10. Questions for review

1. Does the memory-model recommendation (section 4.1) survive contact with
   the required workloads, and what workload would force a different answer?
2. Is explicit result-value error handling the right default for agent-written
   code, or does it produce boilerplate that agents get wrong more often?
3. Which requirement in section 1.1 is hardest to verify mechanically, and
   should it be reworded?
4. Is the M1 target order (Linux x86-64, then Windows x86-64) right for a
   CI-only project?
5. Which of the section 4 questions should be decided by RFC before any
   compiler code is written?

## 11. References

- Rattle repository: <https://github.com/anthropics/rattle>.
- Rattle language README at commit
  `3237c1496bb7566637d2bacf51c67d8c984d4e56`:
  <https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md>.
- [GOVERNANCE.md](../../GOVERNANCE.md),
  [CONTRIBUTING.md](../../CONTRIBUTING.md),
  [docs/STANDARDS.md](../STANDARDS.md).
