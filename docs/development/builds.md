# Build time and disk use

Two different builds matter to Reef. Cargo builds the Rust compiler and its
tests. The resulting `reef` executable builds a user's program. The
[CI workflow](../../.github/workflows/ci.yml) measures the first today.
All build and test runs for this project take place in GitHub Actions.

## Rust workspace settings

| Setting | Reason | Trade-off |
| --- | --- | --- |
| [Workspace profile](../../Cargo.toml) sets `profile.dev.debug = 0` | Avoid debug data in dependency libraries, test executables and separate symbol files. The test profile inherits this setting. | Less information for a debugger or backtrace. Assertions, overflow checks and the release profile keep their defaults. |
| [Cranelift dependency](../../compiler/Cargo.toml) and [codegen module](../../compiler/src/lib.rs) use the [driver's target condition](../../compiler/src/driver.rs) | Compile the native backend only for Linux x86-64. The parser, checker and driver remain available on other Rust targets. | The unpublished Rust library's `codegen` module and its tests are absent elsewhere. A valid source still reaches the unsupported-host driver error there. |
| `CARGO_INCREMENTAL=0` in the compiler job | Avoid writing per-crate incremental state that a fresh runner cannot reuse. | An edit within the same job could require more work. The workspace retains Cargo's normal incremental setting outside this job. |
| One locked dependency cache | Reuse compiled dependencies and downloaded crate archives across runs. | Transfer and extraction take time. Track total job time as well as compilation. |

For a CI investigation that needs source-level debugging, set
`CARGO_PROFILE_DEV_DEBUG=2` and `CARGO_PROFILE_TEST_DEBUG=2` for the
diagnostic job and isolate its target directory. The manual comparison
uses these settings for its baseline. See [Cargo profiles](https://doc.rust-lang.org/cargo/reference/profiles.html).
Reef's own diagnostic codes, paths, positions and arithmetic checks remain
part of the language contract regardless of Rust debug symbols.

Changing profiles creates a new set of artifacts. Existing build directories
can contain older profiles, hard links, examples and unrelated reports.
The workflow operates in temporary runner directories. It never reclaims
space from an existing developer workspace.

## Cache ownership and limits

1. On a pull request or push to `main`, restore the exact key for the cache
   generation, OS, architecture, Rust pin and hash of the lockfile, both
   manifests, optional Cargo configuration and workflow. No fallback keys
   are configured. Fetch the locked Linux sources before timing the build.
2. Build test executables, then run the full workspace suite on hits and
   misses alike. A cache hit only indicates archive restoration. Cargo can
   still decide to rebuild crates.
3. Only a successful `compiler` job on a push to `main` with a cache miss
   prepares an archive. In its temporary target directory, `cargo clean -p
   reef` removes the workspace package outputs. Keep dependencies, the
   registry index and compressed crate downloads. Exclude the unpacked
   registry sources and the rest of Cargo's home.
4. Skip upload when the combined on-disk input exceeds **512 MiB**. This
   cap applies per cache entry. The hosting service manages aggregate
   retention and eviction. Pull requests and manual comparisons never save
   an archive through this workflow.

If a restored dependency appears stale, compare a manual clean run on the
same revision, inspect the Cargo rebuild log and identify the missing key
input. Bump the cache generation when changing the storage contract.
Disable restore and save together if transfer costs outweigh reuse. Keep
the full suite in either case.

## Reading the CI measurements

Open **Actions > CI** and select a run for the exact revision. The compiler
summary reports elapsed milliseconds for `cargo test --locked --workspace
--no-run` and allocated MiB in its target directory at that point. GNU
`du -sm` counts hard-linked files once and rounds up. The table excludes
setup, cache transfer, the explicit fetch step, executing tests, the Rust
toolchain and the registry. Peak storage can exceed this snapshot.
Use the individual step durations and total job duration to assess savings.

Select **Run workflow** on a revision containing this workflow to compare
settings. Manual runs skip cache restore and upload, fetch once and build
two separate targets on the same Linux runner.

| Sample | Debug level | Incremental | Target state |
| --- | --- | --- | --- |
| Full debug, cold | 2 | On | Empty |
| Full debug, unchanged | 2 | On | Same target, no source changes |
| CI, cold | 0 | Off | Empty |
| CI, unchanged | 0 | Off | Same target, no source changes |

The full suite runs with the CI settings. The comparison measures the
combined profile change on Linux. A warm filesystem may favor the second
build. The unchanged row measures Cargo reuse without an edit. Separately,
the manual job checks that the Windows x86-64 MSVC dependency tree excludes
Cranelift and that the Rust library and binary type-check for that target.
This check neither links nor runs a Windows executable.

Before making a performance claim, collect at least five comparable runs.
Record revision, run URLs, runner image, CPU class, Rust version, lockfile,
cache state, elapsed time, target size, suite result and total job time.
Report the median and range for each group. Compute the change as
`(new - baseline) / baseline` for nonzero baselines. Keep misses, hits and
manual runs separate. Compare cache value with normal runs of the same
workload. If the median total job time grows, inspect transfer and rebuild
costs before expanding the cache. A smaller directory alone establishes
only a storage result.

## Measuring the Reef compiler itself

The following is a proposed experiment. M1 [`REQ-089`](../spec/cli.md)
exposes one AOT build path with no incremental mode. Measure that path in
CI with a fixed compiler binary, host CPU features, system linker, input
paths and output filesystem. Time the compiler process separately from
program execution. Include [hello](../../compiler/tests/fixtures/hello.rf)
for startup and linking, [fib](../../compiler/tests/fixtures/fib.rf) for
calls, [print cases](../../compiler/tests/fixtures/print_cases.rf) for output
lowering and a versioned generated workload for scale. Record wall time,
peak resident memory, bytes written, output size and observable behavior.

For future separate compilation, first record an uncached reference result.
Then measure no change, a private body edit, a public type change and a
changed dependency. Give each stage the smallest complete set of inputs.

| Stage | Inputs that can invalidate reuse |
| --- | --- |
| Parse | Source bytes, grammar version and parsing options |
| Check | Parsed module, imported public signatures, language rules and checker version |
| Generate | Typed bodies, layouts, specializations, inlined bodies, compiler and backend versions, target features, flags and paths embedded in traps |
| Link | Objects, native libraries, linker identity, scripts and arguments. Re-link on unknown inputs. |

Bound disk use per workspace, publish entries atomically and evict unused
entries first. A missing, interrupted or incompatible entry triggers a
rebuild. Test eviction, concurrent writers and a changed source path.
Compare diagnostics, exit status, program output and trap behavior with a
clean build. Compare object bytes under [`REQ-088`](../spec/cli.md) only
when its inputs match. Treat final executable reproducibility as a
separate release experiment.
