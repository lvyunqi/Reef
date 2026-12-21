# Reef

Reef (pronounced /riːf/) is a programming language project. The design is
being worked out in the open. The repository holds the M1 specification under
[docs/spec/](docs/spec/README.md), the `reef` compiler under
[compiler/](compiler/), and the project's governance documents and templates.

## Status

Pre-alpha. M1 is the first vertical slice of the compiler and its
specification is frozen in [docs/spec/](docs/spec/README.md). Nothing is
stable, and nothing here is a released artifact. See
[GOVERNANCE.md](GOVERNANCE.md) for how decisions are made and how the project
is run.

## Repository rules

- [CONTRIBUTING.md](CONTRIBUTING.md): workflow, commit and pull-request rules.
- [GOVERNANCE.md](GOVERNANCE.md): roles, decision making, and release process.
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md): expected behavior.
- [SECURITY.md](SECURITY.md): how to report security issues.
- [docs/STANDARDS.md](docs/STANDARDS.md): standards and conventions this
  repository adopts.

## Building and testing

The only supported way to build and test Reef is the `compiler` job of the
GitHub Actions workflow in `.github/workflows/ci.yml`. It builds the workspace
and runs the test suite on `ubuntu-latest`. CI builds `reef` on Linux x86-64
and runs the end-to-end suite, which compiles, links, and executes `hello.rf`
and `fib.rf` and checks that they print `hello` and `fib(30) = 832040`.

Local builds are not part of the project's evidence. The specification lives
in [docs/spec/README.md](docs/spec/README.md); the M1 command line is
`reef build <file.rf> [-o <output>] [--error-format=text|json]`.

## License

Apache License 2.0. See [LICENSE](LICENSE).
