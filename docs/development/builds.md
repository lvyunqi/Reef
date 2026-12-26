# Build time and disk use

Two different builds matter to Reef. Cargo builds the Rust compiler and its
tests. The resulting `reef` executable builds a user's program. The
[CI workflow](../../.github/workflows/ci.yml) measures both: the Rust test
build in the `compiler` job's summary, and the `reef` AOT build in the
measurement step described [below](#the-measurement-implemented-in-ci).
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
   manifests and optional Cargo configuration. The workflow file itself is
   not part of the key, so a change to unrelated CI steps or documentation
   does not invalidate the dependency cache; bump the generation suffix when
   the toolchain pin or the storage contract changes. No fallback keys are
   configured. Fetch the locked Linux sources before timing the build. The
   build step also records the cache hit state and the restored target size
   in the job summary, next to the build time and post-build target size.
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

M1 [`REQ-089`](../spec/cli.md) exposes one AOT build path with no
incremental mode. The measurement pins the compiler binary, the input paths
and the output filesystem, and records the host's CPU model, kernel and tool
versions with each attempt. It times the compiler process separately from
program execution and covers [hello](../../compiler/tests/fixtures/hello.rf)
for startup and linking, [fib](../../compiler/tests/fixtures/fib.rf) for
calls, [print cases](../../compiler/tests/fixtures/print_cases.rf) for output
lowering and a versioned generated workload for scale. It records wall time,
peak resident memory, bytes written, output size and observable behavior.
The runner's CPU feature set is not pinned across runs, so a comparison across
runner images is not supported.

### The measurement implemented in CI

The `compiler` job of the [CI workflow](../../.github/workflows/ci.yml) runs
[`scripts/measure_reef_build.py`](../../scripts/measure_reef_build.py) after
the full suite. The step builds `reef` once, installs that executable outside
the workspace, then runs the script for three fresh attempts on a pull request
or a push to `main` and for five on a manual run. Every attempt gets its own
empty inputs and output directories, so a run never reuses an earlier
artifact.

The step has no event or branch condition: every run that reaches it starts
the measurement, on a pull request, a push to `main` or a manual run. Reaching
it is not automatic: formatting, the locked fetch, the test build or the full
suite run before it, cancellation can stop the job earlier, and a pull request
from a first-time contributor can wait for maintainer approval before any job
runs. When approval is pending the run reports `action_required` with no jobs
and no measurements; it is not a pass and not a failure.

Both files are published by writing a temporary file in the same directory,
flushing and syncing it, and renaming it into place. A reader of the
destination never sees a partial record. Cleanup of the temporary sibling is
not guaranteed: a hard termination, or a failing unlink during exception
handling, can leave a `.tmp` file next to the destination, and no directory
sync makes the rename durable across power loss. The two files are published
separately, so a failure between them can leave a `report.json` from this
attempt beside a `summary.md` from an earlier one. The script writes
`report.json` before it builds the Markdown summary, so the per-run evidence
survives a defect in summary generation. If the summary fails after the raw
report was written, the script prints the error, exits nonzero and leaves the
report in place; it does not claim a complete summary. Without `--json` there
is nothing to fall back on, so a summary failure then fails the step with no
record. An explicit `--work-dir` is removed when the script reaches its setup,
before any measurement is taken, so records from an earlier run in that
directory do not survive a later failure; a failure before that point (a
missing `--compiler`, for example) exits earlier and can leave stale files
in place. CI uses a fresh directory per attempt.

A following step selects the record files from a strict pattern:
`attempt-<digits>/report.json` and `attempt-<digits>/summary.md` only, and only
for the attempts this run planned (`1..MEASURE_REVISIONS`, written without a
leading zero, so an `attempt-01` or `attempt-04` in a three-attempt run is an
unexpected record and is never staged). Every candidate path is validated
*before* anything is copied, so a step that fails for an unexpected path leaves
no uploaded file behind. A temporary sibling written by `write_text_atomic`
(`report.json.<random>.tmp`) or a nested lookalike never matches the pattern
and never reaches the upload. When the measurement step succeeded, the accepted
set must be exactly the expected two files per attempt, every file must be
non-empty, and each `summary.md` must equal, byte for byte, a fresh
`write_summary` rendering of its own `report.json` (a check on the source
pair before staging); otherwise the step fails without writing a manifest.
Files are staged in a temporary directory that is renamed into place only
once every entry is copied and hashed, so a mid-copy failure leaves the final
upload tree empty while temporary bytes may remain in the staging tree. The
listing step compares each
successful `summary.md` with a fresh rendering of its own `report.json`
(source pairs) and then hashes the staged bytes; it does not bind the staged
bytes to the bytes the aggregation step saw, so a substitution after
aggregation and before staging is not detected. The upload step runs only
when the listing step succeeded; a confirmation for a failed listing reports
that the listing failed and the upload was skipped, without claiming nothing
was staged; a source `report.json` without its `summary.md` remains eligible
for retention after a failed measurement. A failure while publishing the manifest or renaming the staging tree
attempts both cleanups independently, reports any path that remains or cannot
be inspected (`cleanup incomplete: ...`), and the gate still keeps the upload
action from running; every cleanup failure of the previous manifest, upload tree or
staging tree, and a partial staging copy that cannot be removed, is
collected with its operation and path in the same listing summary, and a
path that cannot be inspected is reported separately from one confirmed to
remain instead of escaping as an uncaught error. A failure to create or
remove the temporary rendering directory, and a report document too deeply
nested to decode, are reported in that same summary too. The
producer script is imported only when a successful measurement needs a fresh
rendering of a summary, so an early failure with no records never fails again
because the checkout is missing. The manifest of their paths, sizes
and SHA-256 digests is written only when the set is accepted, and the step
states plainly when there are none. A further step uploads the manifest
and that directory as the `reef-aot-build-measurement` artifact with
`if-no-files-found: ignore`: a run that failed before the first measurement
produced nothing to upload and must not fail again while reporting that. A last
step reads the manifest back and fails when the manifest is malformed — not
JSON, a repeated object key, not an object, no `files` list, an entry whose
`path` is outside the planned set or repeated, a `size` that is not a
non-negative integer, a `sha256` that is not 64 lowercase hex digits, or an
`expected_attempts` that is not the integer it was passed — when the
measurement step succeeded but
the set is not exactly the expected two non-empty files for every attempt it
ran, or when records existed but the upload did not report both an artifact
id and a digest. A missing manifest is accepted only when the measurement did
not succeed: a successful run with no manifest is a failure, while a failed
run that produced nothing has no manifest to read. On the success path it prints
the artifact id, its recorded SHA-256 and the count of listed record files
(the manifest the action also uploads is not counted). The artifact id and
digest are only required to be non-empty: the confirmation does not compare
the digest with the staged bytes or reject an unusual spelling, so a
malformed value from the action would still be printed. That confirmation
covers what the runner handed to the artifact service; the manifest lets a
later reader check the files once downloaded, but nothing here downloads the
artifact back, and a later retention or permission change is outside it.
After a failed measurement, eligibility is per file: each canonical record
file that exists is eligible for retention, subject to the listing accepting
the candidate set and the upload action succeeding; the step does not require
a complete set. An attempt can therefore contribute a `report.json` without a
`summary.md` when summary generation failed after the raw report was written,
or when the attempt was interrupted between the two publishes; the missing
companion is not synthesized and does not fail the listing. A temporary file
next to a record, a file outside the canonical pattern and the step summary
itself are never part of the artifact. The listing enumerates the measurement
directory and each `attempt-*` directory with `os.scandir`, reports a scan
error for a directory it cannot read instead of treating it as empty, and
inspects only `report.json` and `summary.md` entries, so an extra file that
does not match the candidate pattern (`attempt-1/old-report.json`,
`attempt-2/deep/report.json`) is never probed and does not block the listing.
A stale first summary passes the aggregation step and fails the listing; the
shell appends the aggregation summary before the listing runs, so the
aggregate table is printed even when the listing later rejects that summary.

That artifact is the citable record for one revision. Link the run and the
artifact instead of quoting numbers from a step summary, which belongs to its
own run and is not rewritten by a later one.

The job's own summary table groups the run records by workload across every
attempt. A row therefore covers only that workload's runs: its build count is
the number of those runs, its medians and ranges are computed from them, the
output sizes are listed once per attempt so a difference between attempts
stays visible, and `stdout matches` reads `yes` only when every one of that
workload's runs matched its expected stdout. Before rendering, the step
requires exactly the attempts it ran, one matching report each, no extra
matching candidate and no renamed copy, and it binds each record to its own
attempt. All three embedded scripts decode JSON with a hook that rejects a
repeated object key (`duplicate object key`), because Python otherwise keeps
the last duplicate silently; a report or manifest that repeats a field is
therefore rejected instead of passing checks against one copy. Each
`report.json` carries the attempt index at the top level, in its environment
block, on every workload and on every run, plus the expected workload list;
every run also carries the revision, the compiler digest, the inputs digest
and its own input
digest, and the aggregate block repeats the attempt index, the workload list
and counts derived from those runs. The step also compares `github_run_id`, `github_run_attempt` and `github_sha`
with the workflow run it is executing in, so a record copied from another run
of the same inputs and index is rejected, requires the digests to be 40- or
64-character lowercase hex, binds each attempt's environment paths (`work_dir`,
`inputs_dir`, `output_root`) and every run's `input_path`, `output_dir` and
`output_path` to that attempt directory, requires the environment's
`compiler_sha256` to equal the installed compiler binary and its
`workflow_run_url` to equal the run link derived from the runner variables,
requires the stored `compiler` path, `github_repository`, `github_server_url`,
`workflow_sha`, `github_ref`, `runner_os`, `runner_arch`,
`runner_image_os` and `runner_image_version` to equal the runner's own
variables (see the runner-field conditions below), requires `time_tool`
to be `/usr/bin/time`, requires `cpu_count` to equal the host's CPU count,
requires `output_filesystem_device` and `output_filesystem` to equal the
device and mount (`mount_point_for`) of the attempt's output directory, and
requires `compiler_version` to equal the installed binary's `--version`
output (read through the producer's checked invocation, so a failed or empty
version output fails the step rather than matching a record),
requires the generated workload's input digest to
equal the environment's `generated_workload_sha256`, and checks the
environment's generator facts (version, source digest, each workload's
expected stdout, input digest and byte size, and the lock/manifest digest)
against the checked-out `scripts/measure_reef_build.py`, so a record cannot
pair its own consistent digests or name a workload a different input, and
requires the stored
derived numbers to agree with the raw runs: timings finite and non-negative,
counts non-negative integers, `bytes_written` equal to `filesystem_output_blocks`
times 512, `output_size_bytes` at least 120 (the smallest complete ELF header
plus one program header), `output_allocated_bytes` a multiple of 1024 (the
unit of `du -sk`), the compiler's stdout and stderr sizes zero,
`program_stderr_bytes`
zero, `program_stdout_bytes` equal to the UTF-8 length of the workload's
expected stdout, and the stored `program_wall_median_ms`, `median_wall_time_ms`
and `median_peak_resident_kib` equal to the medians recomputed from the runs.
The step rejects a record whose index does not match its directory, whose
workload list or order differs from the four expected names, whose revision,
compiler or inputs digest differs between attempts or between a run and its
environment block, whose aggregate counts disagree with its runs, or whose
run records a failed build, a nonzero program exit or a missing stdout match.
A copied, substituted, mixed or failed record that disagrees with the run
or the checkout therefore fails the aggregation step instead of producing a
table that still reads `yes`; a stale `summary.md` is a separate case: the
aggregation does not render or compare the summary, so the table is printed
and the listing step later rejects the stale file. What fails is an internal
contradiction: a stale attempt
index, a directory that does not match the index, an environment path that
does not sit under its attempt directory, a revision, compiler or inputs
digest or compiler version that differs between attempts (the failure names
the differing fields), a recomputed median, count or byte total that
disagrees with the raw runs, a runner identity field or host observation
(`cpu_count`, `output_filesystem_device`, `output_filesystem`) that
contradicts the job's own values. The listing adds a further failure for a
`summary.md` that is not a fresh rendering of its own report. Equal timings
are not a contradiction, and a
median that differs from another attempt's is not rejected as such; only a
stored value that disagrees with the raw runs of its own record is.

The runner fields are compared under three conditions. `compiler` is
compared with the installed compiler path. `github_repository`,
`github_server_url`, `runner_os`, `runner_arch`, `runner_image_os` and
`runner_image_version` are always compared with the runner's own
variables, which the producer records as an empty string, or as its
`unknown` default for the four runner fields, when a variable is absent.
`workflow_sha` and `github_ref` are compared only when the runner supplies
them; with the variable absent the stored value is not constrained, so a
record from a runner without those variables is not cross-checked on them.

A coherent copy is still not detected: copying one attempt's whole record over
the other attempt's file, updating every attempt index, work, input and output
path component to the other attempt, and re-rendering the summary from that
copy, passes the aggregation, the listing and the confirmation, because every
field then agrees with itself and with the runner. A runner metadata field
the step does not compare, such as `cpu_model`, `kernel` or a tool version, is
not detected either; the host CPU count, output device/mount and installed
compiler version are compared, so a coherent copy on the same host still
passes, while a different host's record fails only when one of those compared
observations differs. Different machines that share every compared field can
still agree. When no mountinfo is available the mount is recomputed as
`unknown`, and the device still has to equal the live host's device for the
attempt's output directory. The digest binding shows the records agree with each
other and with this run; it is not a signature, so a reader still trusts the
workflow that produced them.

The detailed Markdown summary appended from attempt 1 describes that attempt
alone and prints per-workload rows. The aggregate block exists only in
`report.json`: the pooled wall and RSS medians mix workloads,
`total_peak_resident_kib_sum` adds independent peaks rather than measuring a
simultaneous peak, and neither total is a disk figure. Read the per-workload
rows for comparisons. The summary carries the environment lines, the
per-workload table and the raw per-run table; the JSON report also holds the
compiler exit code and stream sizes, the program's stdout and stderr sizes and
the GitHub rerun counter.

Each attempt builds the four inputs in the table below once and executes the
resulting program once. The inputs live in a directory private to the attempt,
the output of a build goes to its own empty directory, and the GNU `time`
report is written outside the measured output directory so it cannot inflate
the recorded bytes.

| Workload | What it exercises | Expected stdout |
| --- | --- | --- |
| [`hello.rf`](../../compiler/tests/fixtures/hello.rf) | Startup and linking | `hello` |
| [`fib.rf`](../../compiler/tests/fixtures/fib.rf) | Calls and recursion | `fib(30) = 832040` |
| [`print_cases.rf`](../../compiler/tests/fixtures/print_cases.rf) | Output lowering for every printable form | One line per `print` case, including the empty call |
| `generated_workload_v1.rf` | Scale: 64 indexed helpers with 6 conditional statements each, plus `f0_identity` and `main` (66 functions in all) | `generated_workload_v1 total=7519 checksum=7455` |

The script generates the scale workload itself from constants defined in
[`scripts/measure_reef_build.py`](../../scripts/measure_reef_build.py)
(`GENERATED_FUNCTIONS` and `GENERATED_BODY_STATEMENTS`); the summary records
the generator version and the SHA-256 of the generated source, not the
constants themselves, so the input carries no hand-written file to drift. It
computes the expected stdout independently of the compiler instead of reading
a stored golden file.

Recorded per build:

| Field | Source | Reading |
| --- | --- | --- |
| `wall_time_ms` | Python monotonic clock around the whole `time` invocation | End-to-end build wall time, including linker process start |
| `time_tool_elapsed_s` | GNU `time` `%e` | Elapsed time of the compiler process the tool ran, which brackets less than the Python clock. It is a second observation, not a check of the same interval |
| `peak_resident_kib` | GNU `time` `%M` | Peak resident set of the largest traced process, KiB |
| `bytes_written` | GNU `time` `%O` (`ru_oublock`) multiplied by 512 | I/O-accounting estimate of bytes the child wrote. Not the artifact size |
| `output_size_bytes` | `stat` of the produced executable | Exact size of the artifact |
| `output_allocated_bytes` | `du -sk` of the output directory | Allocated space, rounded up the way `du` reports it |
| `program_wall_time_ms` | Python monotonic clock around the program | Execution time of the produced executable, kept separate from the build |

Both `peak_resident_kib` and `bytes_written` are block and resident-set
accounting. They are comparable between runs of this workflow on the same
runner image, and they are not a measurement of compression ratio, cache
traffic or the size of the artifact. Never substitute `output_size_bytes` for
`bytes_written`: a compiler that writes an object file, links it and removes
temporary files writes far more than the executable it leaves behind.

The Markdown summary is rendered from `report.json` and selects a subset of
its fields: the environment lines, one row per workload with its input source,
median build wall time and range, median peak RSS, median bytes written,
median output size, program exit status, output match flag and median program
wall time, and a raw per-run table with the run number, build wall time, GNU
`time` elapsed time, peak RSS, output blocks, bytes written, output size,
allocated output bytes, program wall time, program exit status and stdout
match flag. Each workload section also repeats its input path, input digest
and expected stdout. `report.json` holds the full records: every environment
field, the per-workload input path, input byte size, input digest and expected
stdout, each run's metrics including the compiler exit status and the
compiler's and program's stdout and stderr byte counts, the aggregate block
and the GitHub rerun counter. The run URL is present only when the runner
exposes the repository, server and run identifiers; otherwise the field reads
`unavailable` rather than breaking the summary. An input path lives on the
run records, so the summary reads it there through one helper that refuses to
report a workload whose runs disagree or whose run list is empty, instead of
reading a path the workload record does not hold.

The payload also carries an aggregate block derived from those same run
records: `build_count` counts builds, `program_run_count` counts the produced
programs that were executed, `total_bytes_written` sums the per-run
`ru_oublock` estimates, `total_output_size_bytes` sums the exact artifact
sizes and `total_peak_resident_kib_sum` sums the per-run peak RSS values.
None of those totals is a disk figure and none is a performance threshold.

Behavior checks, which the script enforces and the metrics do not replace:

1. Every build must exit 0, write nothing to stdout or stderr, leave
exactly the one expected file in its output directory, and leave the working
directory (where the build runs) with the same entries it had before. The
output directory inventory is stricter than REQ-087 on one point: a scratch
directory that survives the best-effort cleanup after the rename is ignored
by the compiler, but it is an extra entry here and fails the measurement. The
input digest is taken when the workload is staged and checked again just
before and just after each build, so a build that left its own input changed
is rejected and the recorded digest describes the staged bytes rather than
whatever was on disk after the build. A build that rewrote
the same bytes, or restored the old bytes before exit, leaves the digest
unchanged and is not detected.
2. Every produced program must exit 0, write nothing to stderr, and print
   exactly the expected stdout for its workload.
3. A failed check ends the step with a nonzero status, and a summary that
   cannot be rendered also ends it nonzero after `report.json` is written, as
   does a record set the aggregation rejects. A slow build does not: the
   recorded numbers are observations, not a threshold.

The expected stdout is not copied from a recording of current behavior: for
the three fixtures it is the bytes the fixture prints under
[`REQ-061`](../spec/io.md) to [`REQ-064`](../spec/io.md), and
`expected_generated_output` computes the generated workload's stdout
independently of the compiler. The table below lists what the measurement
checks and what each check can and cannot observe:

| Contract clause | What the measurement would catch |
| --- | --- |
| [`REQ-087`](../spec/cli.md): a successful build is silent | A compiler that starts printing progress, a summary or a warning on a successful build |
| [`REQ-087`](../spec/cli.md): the object file is removed and nothing else is left behind | An intermediate object file, a temporary link script, any extra entry in the output directory, or a new entry left in the working directory the build runs in |
| [`REQ-061`](../spec/io.md) to [`REQ-064`](../spec/io.md): the produced program prints the expected bytes | A program whose runtime output differs from the expected stdout, writes to stderr or exits nonzero |
| [`REQ-084`](../spec/cli.md): the compiler never executes the program during a build | Only observable output and leftovers: a build that reports the program's output, or leaves files the program would write. A build that ran the program with its streams suppressed and no visible side effect would pass this measurement; the direct execution evidence is `tests/cli.rs::req_084_build_does_not_execute_the_linked_program`, where a stand-in linker produces a program that writes a marker file and the test checks that the marker is absent right after the build and created once the program is run. |

Recorded once per attempt, not per build: the attempt index, the runner image
variables, runner OS and architecture, CPU model and count, kernel release,
`rustc`, `cargo`, `cc`, `ld` and GNU `time` versions, the SHA-256 of the
measured `reef` binary, a digest over `Cargo.lock` and both manifests, the
workload generator version plus the SHA-256 of the generated source, and the
filesystem and device holding the output directory. The mount is read from
`/proc/self/mountinfo` with the kernel's octal escapes decoded before matching;
fields are split on ASCII spaces only, so a non-breaking space in a mount
path stays part of field five.
The summary also carries the revision, the attempt index and the workflow run
URL. It does not carry the runner host name, and it does not carry the GitHub
rerun counter.

### Limits of these numbers

A runner is not a quiet machine. Treat each build as one sample, keep the
median and range across the attempts, and keep pull-request runs separate from
manual runs and from earlier revisions. A link step, a cold page cache and a
shared runner CPU can all dominate a small workload. `hello` therefore
measures process startup and the linker, not the compiler's own throughput,
and `fib` spends its time in the produced program, which the build metrics
exclude on purpose.

The summary never claims a regression from a single pair of builds. Before
making a performance claim, compare at least five runs of the same workflow on
comparable runner images, at the same revision for a repeatability baseline
and at the two revisions being compared for a change, and report the median
and the range. Group pull-request runs, pushes to `main` and manual runs
separately, and state the cache state of each. Keep the behavior checks in
both cases: a smaller or faster artifact is worthless if the program no longer
prints the expected output.

The measurement does not cover reproducibility of the executable, split
compilation, an incremental rebuild, or any host other than Linux x86-64. It
says nothing about the Rust workspace build, which the earlier section of
this page measures separately.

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
