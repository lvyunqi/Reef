# Reef documentation

## Choose a starting point

| Question | Read | Check against |
| --- | --- | --- |
| What can I write today? | [M1 guide](guide.md) | [Program fixtures](../compiler/tests/fixtures/) |
| What does this program mean? | [M1 specification](spec/README.md) | [Traceability and known gaps](spec/conformance.md) |
| Why did a build fail? | [CLI](spec/cli.md) and [diagnostic registry](spec/diagnostics.md) | [CLI tests](../compiler/tests/cli.rs) and [diagnostic tests](../compiler/tests/diagnostics.rs) |
| Why was a rule chosen? | [RFC decisions](rfcs/README.md) | The decision and scope in the relevant RFC |
| How do I change Reef? | [Development workflow](development/README.md) | [Contribution rules](../CONTRIBUTING.md) and [CI](../.github/workflows/ci.yml) |
| Where do build resources go? | [Build guide](development/builds.md) | The compiler job summary for the exact revision |
| What is being considered? | [Design index](design/README.md) and [delivery plan](development/roadmap.md) | [Open questions and experiments](design/0002-language-and-tooling.md) |
| How would M2 work? | [Library and client design](design/0004-m2-library-and-client.md) | [Draft acceptance contract](rfcs/0008-m2-library-and-client.md) and [delivery steps](development/m2-delivery.md) |
| How is a release made? | [Governance](../GOVERNANCE.md) | [Changelog](../CHANGELOG.md) and [standards](STANDARDS.md) |

## Read claims in context

- The owner froze the provisional M1 specification as the implementation
  target. Accepted RFCs record decisions in their respective areas. Flag
  any conflict for review and link both passages.
- Tests demonstrate particular cases. Check the gap table before extending
  a result to a different host, target or input.
- Design and roadmap documents guide future RFCs. A command or example in a
  draft can be unavailable in M1. The [current CLI](spec/cli.md) lists the
  supported interface.
- Cite a rule as, for example, [diagnostics.md](spec/diagnostics.md)
  `REQ-072`. Always qualify a design number or RFC number with its series.
  Design 0001 also has its own early set of requirement identifiers.

Keep each rule in its specification chapter, the reason for a decision in
its RFC, and evidence in the tests and conformance table. Link those records
from guides when behavior changes. Report security concerns through the
[private reporting process](../SECURITY.md).
