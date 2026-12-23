# Reef

Reef (pronounced /riːf/) is a general-purpose programming language in
development for people and coding agents. The goal is to make a change easy
to review from the affected code, the language rules and compiler feedback.

## Status

**Pre-alpha.** M1 compiles one source file to a Linux x86-64 executable.
It supports functions, recursion, local bindings, control flow, checked
integer arithmetic, booleans and `print`. Source diagnostics have text and
JSON forms. The [M1 specification](docs/spec/README.md) is frozen for this
milestone. There is no stable release.

```reef
fn main() {
    print("hello");
}
```

The [hello fixture](compiler/tests/fixtures/hello.rf) exercises this program.
The M1 command is `reef build <file.rf> [-o <output>] [--error-format=text|json]`.

## Documentation

Start with the [documentation index](docs/README.md).

| Task | Where to start |
| --- | --- |
| Write or repair an M1 program | [Guide for people and agents](docs/guide.md) |
| Check a rule against the implementation | [Specification](docs/spec/README.md) and [conformance](docs/spec/conformance.md) |
| Change the compiler | [Development workflow and source map](docs/development/README.md) |
| Coordinate work across nodes | [Role skills](AGENTS.md) and [issue handoffs](docs/development/agent-workflow.md) |
| Investigate build time or disk use | [Rust builds and performance measurements](docs/development/builds.md) |
| Evaluate future language features | [Design proposals](docs/design/README.md) and [delivery plan](docs/development/roadmap.md) |
| Find or propose a decision | [RFC index](docs/rfcs/README.md) |

## Repository rules

- [CONTRIBUTING.md](CONTRIBUTING.md): workflow, commit and pull-request rules.
- [GOVERNANCE.md](GOVERNANCE.md): roles, decision making, and release process.
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md): expected behavior.
- [SECURITY.md](SECURITY.md): how to report security issues.
- [docs/STANDARDS.md](docs/STANDARDS.md): standards and conventions this
  repository adopts.

## Building and testing

Builds and tests run only in [GitHub Actions](.github/workflows/ci.yml).
The `compiler` job builds the Rust workspace and runs unit, CLI, diagnostic
and end-to-end tests. The `repo-checks` job validates repository conventions.
Read the Checks tab for the pull request head. The run summary reports
Rust test build time and disk use.

## License

Apache License 2.0. See [LICENSE](LICENSE).
