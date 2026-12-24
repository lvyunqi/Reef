#!/usr/bin/env python3
"""Measure the Reef compiler's AOT build in a controlled CI environment.

Run only from GitHub Actions; see CONTRIBUTING.md. The measurements are
observations, not a performance gate: the script fails only when a build
fails, observable behavior differs, or a recorded value cannot be collected.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "compiler" / "tests" / "fixtures"
GENERATOR_VERSION = 1
GENERATED_NAME = "generated_workload_v1.rf"
# The workloads every measurement attempt must contain, in this order. The
# CI aggregation compares the records against this list so a substituted or
# missing workload name is rejected (recheck17 P3-01).
EXPECTED_WORKLOADS = (
    "hello.rf",
    "fib.rf",
    "print_cases.rf",
    GENERATED_NAME,
)
GENERATED_FUNCTIONS = 64
GENERATED_BODY_STATEMENTS = 6
DEFAULT_RUNS = 3
BLOCK_BYTES = 512

EXPECTED_FIXTURES = {
    "hello.rf": "hello\n",
    "fib.rf": "fib(30) = 832040\n",
    "print_cases.rf": (
        "text\nabc\n0\n-1\n1234567890123456789\n"
        "true\nfalse\nn=42 ok=true\n\n"
    ),
}


def generated_source() -> str:
    """Return the versioned deterministic scale workload in the M1 language."""
    lines = [
        "// generated workload v1: %d helper functions called from main"
        % GENERATED_FUNCTIONS
    ]
    for index in range(GENERATED_FUNCTIONS):
        name = "f%d" % index
        lines.append("fn %s(x: Int) -> Int {" % name)
        lines.append("    let mut acc = x + %d;" % index)
        for step in range(GENERATED_BODY_STATEMENTS):
            lines.append(
                "    if acc < %d { acc = acc + %d; } else { acc = acc - %d; }"
                % (1000 + step, step + 1, step + 1)
            )
        if index:
            lines.append("    return acc + f0_identity(x);")
        else:
            lines.append("    return acc;")
        lines.append("}")
    lines.append("fn f0_identity(x: Int) -> Int {")
    lines.append("    return x;")
    lines.append("}")
    lines.append("fn main() {")
    lines.append("    let mut total = 0;")
    for index in range(GENERATED_FUNCTIONS):
        lines.append("    total = total + f%d(%d);" % (index, index + 1))
    lines.append('    print("generated_workload_v1 total=", total, " checksum=", total - %d);'
                 % GENERATED_FUNCTIONS)
    lines.append("}")
    return "\n".join(lines) + "\n"


def expected_generated_output() -> str:
    """Compute the exact stdout of the generated workload."""
    total = 0
    for index in range(GENERATED_FUNCTIONS):
        x = index + 1
        acc = x + index
        for step in range(GENERATED_BODY_STATEMENTS):
            if acc < 1000 + step:
                acc += step + 1
            else:
                acc -= step + 1
        if index:
            acc += x
        total += acc
    return "generated_workload_v1 total=%d checksum=%d\n" % (
        total,
        total - GENERATED_FUNCTIONS,
    )


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def write_text_atomic(path: Path, text: str) -> None:
    """Publish a complete file by renaming it into place.

    A reader of the destination never sees a half-written record: the file is
    written to a temporary sibling, flushed and synced, then replaced by
    rename. The temporary file is removed when an ordinary exception occurs
    before the replacement; a hard termination or a failing cleanup can still
    leave a `.tmp` sibling, and no directory sync makes the rename durable
    across power loss (recheck16 P3-01, recheck17 P3-03).
    """
    path.parent.mkdir(parents=True, exist_ok=True)
    handle = tempfile.NamedTemporaryFile(
        "w",
        encoding="utf-8",
        newline="\n",
        dir=path.parent,
        prefix=path.name + ".",
        suffix=".tmp",
        delete=False,
    )
    temp_path = Path(handle.name)
    try:
        with handle:
            handle.write(text)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temp_path, path)
    except BaseException:
        temp_path.unlink(missing_ok=True)
        raise


def run_checked(argv: list[str]) -> str:
    proc = subprocess.run(
        argv,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            "%s failed with exit %d: %s"
            % (" ".join(argv), proc.returncode, proc.stderr.strip())
        )
    return proc.stdout.strip()


def allocated_disk_bytes(path: Path) -> int:
    proc = subprocess.run(
        ["du", "-sk", str(path)], capture_output=True, text=True, check=True
    )
    return int(proc.stdout.split("\t", 1)[0]) * 1024


def unescape_mountinfo_path(field: str) -> str:
    """Decodes the octal escapes Linux mountinfo uses for special characters.

    Field five of `/proc/self/mountinfo` writes a space as `\040`, a tab as
    `\011`, a newline as `\012` and a backslash as `\134`. Comparing the
    escaped field against a resolved path would miss a mount whose path
    contains one of those characters (recheck17 P3-04).
    """
    out: list[str] = []
    index = 0
    while index < len(field):
        ch = field[index]
        if ch == "\\" and index + 3 < len(field):
            digits = field[index + 1 : index + 4]
            if all(d in "01234567" for d in digits):
                out.append(chr(int(digits, 8)))
                index += 4
                continue
        out.append(ch)
        index += 1
    return "".join(out)


def mount_point_for(path: Path) -> str:
    """Returns the mount that holds `path`, preferring the longest mount path.

    Mount paths are decoded from the kernel's octal escapes before matching,
    so a mount such as `/mnt/a b` (written `/mnt/a\040b`) still matches a
    resolved target inside it. They are compared before formatting: comparing
    the formatted "mount (fstype)" text would let a short mount such as
    `/mnt` lose to `/` only because ` (overlay)` is longer than `/mnt`
    (recheck16 P3-02, recheck17 P3-04).
    """
    best_mount = ""
    best_fstype = "unknown"
    target = str(path.resolve())
    try:
        # Records are separated by LF only: `str.splitlines()` also breaks on
        # U+2028, U+0085 and vertical tab, which are valid bytes inside a
        # Linux filename (recheck22 P3-04). Read bytes and split on b"\n",
        # decoding each field leniently so a non-UTF-8 path byte cannot break
        # the whole lookup.
        raw = Path("/proc/self/mountinfo").read_bytes()
    except OSError:
        return "unknown"
    for raw_line in raw.split(b"\n"):
        if not raw_line:
            continue
        line = raw_line.decode("utf-8", "surrogateescape")
        left, sep, right = line.partition(" - ")
        # Linux mountinfo separates fields with single ASCII spaces. Using
        # `str.split()` would also split on Unicode whitespace such as a
        # non-breaking space (U+00A0), which is a valid byte in a Linux
        # filename and belongs to field five (recheck21 P3-08).
        fields = left.split(" ")
        if len(fields) < 5 or not sep:
            continue
        mount = unescape_mountinfo_path(fields[4])
        right_fields = right.split(" ")
        fstype = right_fields[0] if right_fields and right_fields[0] else "unknown"
        prefix = mount if mount.endswith("/") else mount + "/"
        inside = target == mount or target.startswith(prefix)
        if inside and len(mount) > len(best_mount):
            best_mount = mount
            best_fstype = fstype
    return "%s (%s)" % (best_mount, best_fstype) if best_mount else "unknown"


def run_input_path(workload: dict[str, object]) -> str:
    """Return the input path a workload's runs used, from the run records."""
    runs = workload["runs"]
    if not runs:
        raise RuntimeError(
            "workload %r has no runs to describe" % workload.get("name")
        )
    paths = sorted({run["input_relative_path"] for run in runs})
    if len(paths) != 1:
        raise RuntimeError(
            "workload %r used more than one input path: %r"
            % (workload.get("name"), paths)
        )
    return paths[0]


def workflow_run_url() -> str:
    """Build the Actions run URL from runner variables, or "unavailable"."""
    server = os.environ.get("GITHUB_SERVER_URL", "")
    repository = os.environ.get("GITHUB_REPOSITORY", "")
    run_id = os.environ.get("GITHUB_RUN_ID", "")
    if server and repository and run_id:
        return "%s/%s/actions/runs/%s" % (server, repository, run_id)
    return "unavailable"


def inputs_digest() -> str:
    digest = hashlib.sha256()
    for name in ("Cargo.lock", "Cargo.toml", "compiler/Cargo.toml"):
        digest.update(name.encode("utf-8"))
        digest.update(b"\0")
        digest.update((ROOT / name).read_bytes())
    return digest.hexdigest()


def collect_environment(
    compiler: Path,
    work_root: Path,
    inputs_dir: Path,
    output_root: Path,
    measurement_index: int,
) -> dict[str, object]:
    image_os = os.environ.get("ImageOS", "unknown")
    image_version = os.environ.get("ImageVersion", "unknown")
    cpu_model = "unknown"
    try:
        for line in Path("/proc/cpuinfo").read_text(
            encoding="utf-8"
        ).splitlines():
            if line.startswith("model name"):
                cpu_model = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    return {
        "runner_image_os": image_os,
        "runner_image_version": image_version,
        "runner_os": os.environ.get("RUNNER_OS", "unknown"),
        "runner_arch": os.environ.get("RUNNER_ARCH", "unknown"),
        "github_run_id": os.environ.get("GITHUB_RUN_ID", ""),
        "github_run_attempt": os.environ.get("GITHUB_RUN_ATTEMPT", ""),
        "measurement_index": measurement_index,
        "github_server_url": os.environ.get("GITHUB_SERVER_URL", ""),
        "github_repository": os.environ.get("GITHUB_REPOSITORY", ""),
        "github_sha": os.environ.get("GITHUB_SHA", ""),
        "github_ref": os.environ.get("GITHUB_REF", ""),
        "cpu_model": cpu_model,
        "cpu_count": os.cpu_count(),
        "kernel": platform.release(),
        "rustc": run_checked(["rustc", "--version"]),
        "cargo": run_checked(["cargo", "--version"]),
        "cc": run_checked(["cc", "--version"]).splitlines()[0],
        "ld": run_checked(["ld", "--version"]).splitlines()[0],
        "time_tool": "/usr/bin/time",
        "time_tool_version": run_checked(["/usr/bin/time", "--version"]).splitlines()[0],
        "compiler": str(compiler),
        "compiler_version": run_checked([str(compiler), "--version"]),
        "compiler_sha256": sha256_file(compiler),
        "work_dir": str(work_root),
        "inputs_dir": str(inputs_dir),
        "output_root": str(output_root),
        "output_filesystem": mount_point_for(output_root),
        "output_filesystem_device": os.stat(output_root).st_dev,
        "inputs_lock_manifest_digest": inputs_digest(),
        "workflow_sha": os.environ.get("GITHUB_WORKFLOW_SHA", ""),
        "workflow_run_url": workflow_run_url(),
        "generated_workload_version": GENERATOR_VERSION,
        "generated_workload_sha256": sha256_bytes(generated_source().encode("utf-8")),
    }


def measure_one(
    compiler: Path,
    input_dir: Path,
    output_root: Path,
    reports_dir: Path,
    workload: str,
    run_index: int,
    identity: dict[str, object],
    input_digests: dict[str, str],
) -> dict[str, object]:
    output_dir = output_root / ("%s-%d" % (workload, run_index))
    output_dir.mkdir(parents=True)
    output_path = output_dir / (workload + ".out")
    report_path = reports_dir / ("%s-%d.time" % (workload, run_index))
    argv = [
        "/usr/bin/time",
        "-f",
        "%e %M %O",
        "-o",
        str(report_path),
        str(compiler),
        "build",
        workload,
        "-o",
        str(output_path),
    ]
    # REQ-087 also says the compiler leaves no other files in the working
    # directory. The build runs with cwd=input_dir, so its entry list must be
    # unchanged after the build; a leftover there would otherwise go unseen
    # because output_dir is the only directory the script inventories
    # (recheck17 P3-05).
    # The digest is taken from the staged bytes and checked again before and
    # after the build; hashing the input only after the build would record a
    # digest of bytes the compiler may have rewritten (recheck21 P3-07).
    input_sha256 = input_digests[workload]
    inputs_before = sorted(entry.name for entry in input_dir.iterdir())
    if sha256_file(input_dir / workload) != input_sha256:
        raise RuntimeError(
            "reef build %s run %d: input changed before the build" % (workload, run_index)
        )
    started = time.perf_counter_ns()
    proc = subprocess.run(
        argv,
        cwd=input_dir,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    wall_ms = (time.perf_counter_ns() - started) / 1_000_000.0
    if proc.returncode != 0:
        detail = proc.stderr.decode("utf-8", "replace").strip()
        raise RuntimeError(
            "reef build %s run %d failed with exit %d: %s"
            % (workload, run_index, proc.returncode, detail)
        )
    if proc.stdout or proc.stderr:
        raise RuntimeError(
            "reef build %s run %d wrote stdout/stderr" % (workload, run_index)
        )
    inputs_after = sorted(entry.name for entry in input_dir.iterdir())
    if inputs_after != inputs_before:
        raise RuntimeError(
            "reef build %s run %d changed the working directory: %r -> %r"
            % (workload, run_index, inputs_before, inputs_after)
        )
    if sha256_file(input_dir / workload) != input_sha256:
        raise RuntimeError(
            "reef build %s run %d rewrote its input" % (workload, run_index)
        )
    if not output_path.is_file():
        raise RuntimeError(
            "reef build %s run %d did not create %s"
            % (workload, run_index, output_path)
        )
    entries = sorted(entry.name for entry in output_dir.iterdir())
    if entries != [output_path.name]:
        raise RuntimeError(
            "reef build %s run %d left unexpected output entries %r"
            % (workload, run_index, entries)
        )
    fields = report_path.read_text(encoding="utf-8").strip().split()
    if len(fields) != 3:
        raise RuntimeError(
            "unexpected /usr/bin/time report for %s run %d: %r"
            % (workload, run_index, fields)
        )
    elapsed_s, peak_kib, output_blocks = fields
    return {
        "workload": workload,
        "run": run_index,
        "measurement_index": identity["measurement_index"],
        "input_sha256": input_sha256,
        "compiler_sha256": identity["compiler_sha256"],
        "github_sha": identity["github_sha"],
        "inputs_lock_manifest_digest": identity["inputs_lock_manifest_digest"],
        "input_relative_path": workload,
        "input_path": str(input_dir / workload),
        "output_path": str(output_path),
        "output_dir": str(output_dir),
        "wall_time_ms": wall_ms,
        "time_tool_elapsed_s": float(elapsed_s),
        "peak_resident_kib": int(peak_kib),
        "filesystem_output_blocks": int(output_blocks),
        "bytes_written": int(output_blocks) * BLOCK_BYTES,
        "output_size_bytes": output_path.stat().st_size,
        "output_allocated_bytes": allocated_disk_bytes(output_dir),
        "compiler_exit": proc.returncode,
        "compiler_stdout_bytes": len(proc.stdout),
        "compiler_stderr_bytes": len(proc.stderr),
    }


def run_program(path: Path) -> tuple[int, bytes, bytes, float]:
    started = time.perf_counter_ns()
    proc = subprocess.run(
        [str(path)],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    wall_ms = (time.perf_counter_ns() - started) / 1_000_000.0
    return proc.returncode, proc.stdout, proc.stderr, wall_ms


def write_summary(path: Path, payload: dict[str, object]) -> None:
    env = payload["environment"]
    lines = [
        "## Reef compiler AOT build measurements",
        "",
        "Observations only; this result is not a performance gate.",
        "",
        "- Measurement attempt: %s" % env["measurement_index"],
        "- Revision: `%s`" % env["github_sha"],
        "- Workflow sha: `%s`" % env["workflow_sha"],
        "- Workflow run: %s" % env["workflow_run_url"],
        (
            "- Runner image: `%s` version `%s`; architecture `%s`; CPU `%s` "
            "(%s logical CPUs); kernel %s"
            % (
                env["runner_image_os"],
                env["runner_image_version"],
                env["runner_arch"],
                env["cpu_model"],
                env["cpu_count"],
                env["kernel"],
            )
        ),
        "- Rust: `%s`; Cargo: `%s`" % (env["rustc"], env["cargo"]),
        "- C compiler: `%s`; linker driver: `%s`" % (env["cc"], env["ld"]),
        "- Time tool: `%s` (%s)" % (env["time_tool"], env["time_tool_version"]),
        (
            "- Compiler binary: `%s` (version `%s`, sha256 `%s`)"
            % (
                env["compiler"],
                env["compiler_version"],
                env["compiler_sha256"],
            )
        ),
        (
            "- Inputs directory: `%s`; inputs digest (lockfiles/manifests): `%s`"
            % (env["inputs_dir"], env["inputs_lock_manifest_digest"])
        ),
        (
            "- Generated workload: `%s` version %s, sha256 `%s`"
            % (
                GENERATED_NAME,
                env["generated_workload_version"],
                env["generated_workload_sha256"],
            )
        ),
        (
            "- Output root: `%s`; filesystem `%s`; device `%s`"
            % (
                env["output_root"],
                env["output_filesystem"],
                env["output_filesystem_device"],
            )
        ),
        "",
        (
            "| Workload | Source | Build wall ms median (range) | Peak RSS KiB median "
            "| Bytes written median | Output bytes median | Program exit "
            "| Output matches | Program wall ms median |"
        ),
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |",
    ]
    for row in payload["workloads"]:
        runs = row["runs"]
        walls = [run["wall_time_ms"] for run in runs]
        rss = [run["peak_resident_kib"] for run in runs]
        written = [run["bytes_written"] for run in runs]
        out_size = [run["output_size_bytes"] for run in runs]
        prog_walls = [run["program_wall_time_ms"] for run in runs]
        exits = sorted({run["program_exit"] for run in runs})
        lines.append(
            "| %s | %s | %.3f (%.3f-%.3f) | %d (%d) | %d (%d) | %d | %s "
            "| %s | %.3f |"
            % (
                row["name"],
                runs[0]["input_relative_path"],
                statistics.median(walls),
                min(walls),
                max(walls),
                statistics.median(rss),
                max(rss),
                statistics.median(written),
                max(written),
                statistics.median(out_size),
                ",".join(str(exit_code) for exit_code in exits),
                "yes" if row["program_output_matches"] else "NO",
                statistics.median(prog_walls),
            )
        )
    lines += [
        "",
        (
            "Bytes written is GNU time `%O` filesystem output blocks "
            "(`ru_oublock`) times 512; it is an I/O accounting estimate. "
            "Output bytes is the exact `stat` size of the linked executable."
        ),
        "",
        "Raw per-run observations:",
        "",
    ]
    for row in payload["workloads"]:
        lines.append("### %s" % row["name"])
        lines.append("")
        lines.append(
            "Input: `%s` (sha256 `%s`); expected stdout: `%r`; stderr empty."
            % (
                run_input_path(row),
                row["input_sha256"],
                row["expected_stdout"],
            )
        )
        lines.append("")
        lines.append(
            "| Run | Build wall ms | time elapsed s | Peak RSS KiB "
            "| Output blocks | Bytes written | Output bytes | Output allocated bytes "
            "| Program wall ms | Exit | stdout matches |"
        )
        lines.append(
            "| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |"
        )
        for run in row["runs"]:
            lines.append(
                "| %d | %.3f | %.3f | %d | %d | %d | %d | %d | %.3f | %d | %s |"
                % (
                    run["run"],
                    run["wall_time_ms"],
                    run["time_tool_elapsed_s"],
                    run["peak_resident_kib"],
                    run["filesystem_output_blocks"],
                    run["bytes_written"],
                    run["output_size_bytes"],
                    run["output_allocated_bytes"],
                    run["program_wall_time_ms"],
                    run["program_exit"],
                    "yes" if row["program_output_matches"] else "NO",
                )
            )
        lines.append("")
    write_text_atomic(path, "\n".join(lines) + "\n")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, help="path to the built reef binary")
    parser.add_argument(
        "--work-dir",
        help=("scratch directory; existing contents are removed before the "
              "measurement and the directory is kept afterwards so its records "
              "can be collected"),
    )
    parser.add_argument(
        "--runs", type=int, default=DEFAULT_RUNS, help="repetitions per workload"
    )
    parser.add_argument(
        "--measurement-index",
        type=int,
        default=0,
        help=("index of this measurement attempt: 1-based when CI passes it, "
              "0 for an unnumbered local run; recorded in the report so a "
              "copied or substituted record is rejected"),
    )
    parser.add_argument("--summary", help="Markdown summary output path")
    parser.add_argument("--json", help="JSON output path")
    args = parser.parse_args(argv)
    if args.runs < 1:
        parser.error("--runs must be at least 1")
    if args.measurement_index < 0:
        parser.error("--measurement-index must not be negative")
    compiler = Path(args.compiler).resolve()
    if not compiler.is_file():
        parser.error("compiler binary not found: %s" % compiler)
    summary_path = Path(args.summary) if args.summary else None
    json_path = Path(args.json) if args.json else None

    if args.work_dir:
        work_root = Path(args.work_dir).resolve()
        if work_root.exists():
            shutil.rmtree(work_root)
        work_root.mkdir(parents=True)
    else:
        work_root = Path(tempfile.mkdtemp(prefix="reef-build-measurement-"))

    try:
        inputs_dir = work_root / "inputs"
        output_root = work_root / "output"
        reports_dir = work_root / "reports"
        inputs_dir.mkdir()
        output_root.mkdir()
        reports_dir.mkdir()

        expected_stdout: dict[str, str] = {}
        for name, text in EXPECTED_FIXTURES.items():
            shutil.copy2(FIXTURES / name, inputs_dir / name)
            expected_stdout[name] = text
        generated = generated_source()
        (inputs_dir / GENERATED_NAME).write_text(
            generated, encoding="utf-8", newline="\n"
        )
        expected_stdout[GENERATED_NAME] = expected_generated_output()
        input_digests = {
            name: sha256_file(inputs_dir / name)
            for name in list(EXPECTED_WORKLOADS)
        }

        payload: dict[str, object] = {
            "measurement_index": args.measurement_index,
            "expected_workloads": list(EXPECTED_WORKLOADS),
            "environment": None,
            "workloads": [],
        }
        payload["environment"] = collect_environment(
            compiler,
            work_root,
            inputs_dir,
            output_root,
            args.measurement_index,
        )

        workload_names = list(EXPECTED_WORKLOADS)
        for workload in workload_names:
            runs = [
                measure_one(
                    compiler,
                    inputs_dir,
                    output_root,
                    reports_dir,
                    workload,
                    run_index + 1,
                    payload["environment"],
                    input_digests,
                )
                for run_index in range(args.runs)
            ]
            program_runs = []
            for run in runs:
                code, out, err, program_ms = run_program(Path(run["output_path"]))
                if code != 0:
                    raise RuntimeError(
                        "program %s exited %d: %s"
                        % (workload, code, err.decode("utf-8", "replace").strip())
                    )
                if err:
                    raise RuntimeError(
                        "program %s wrote to stderr: %r" % (workload, err)
                    )
                expected = expected_stdout[workload].encode("utf-8")
                if out != expected:
                    raise RuntimeError(
                        "program %s stdout %r does not match expected %r"
                        % (workload, out, expected)
                    )
                run["program_exit"] = code
                run["program_wall_time_ms"] = program_ms
                run["program_stdout_bytes"] = len(out)
                run["program_stderr_bytes"] = len(err)
                run["program_output_matches"] = True
                program_runs.append(program_ms)
            if [run["workload"] for run in runs] != [workload] * len(runs):
                raise RuntimeError(
                    "workload %s recorded runs for another workload" % workload
                )
            if any(
                run.get("program_output_matches") is not True
                or run.get("program_exit") != 0
                or run.get("compiler_exit") != 0
                for run in runs
            ):
                raise RuntimeError(
                    "workload %s has a run whose behavior checks failed" % workload
                )
            expected_input_sha = input_digests[workload]
            expected_compiler_sha = payload["environment"]["compiler_sha256"]
            expected_sha = payload["environment"]["github_sha"]
            expected_inputs_digest = payload["environment"]["inputs_lock_manifest_digest"]
            if any(
                run.get("measurement_index") != args.measurement_index
                or run.get("input_sha256") != expected_input_sha
                or run.get("compiler_sha256") != expected_compiler_sha
                or run.get("github_sha") != expected_sha
                or run.get("inputs_lock_manifest_digest") != expected_inputs_digest
                for run in runs
            ):
                raise RuntimeError(
                    "workload %s has a run whose identity fields disagree with "
                    "this measurement" % workload
                )
            payload["workloads"].append(
                {
                    "name": workload,
                    "measurement_index": args.measurement_index,
                    "input_sha256": input_digests[workload],
                    "input_bytes": (inputs_dir / workload).stat().st_size,
                    "expected_stdout": expected_stdout[workload],
                    "program_wall_median_ms": statistics.median(program_runs),
                    "program_output_matches": True,
                    "runs": runs,
                }
            )

        all_runs = [
            run for row in payload["workloads"] for run in row["runs"]
        ]
        payload["aggregate"] = {
            "measurement_index": args.measurement_index,
            "expected_workloads": list(EXPECTED_WORKLOADS),
            "runs_per_workload": args.runs,
            "workload_count": len(workload_names),
            "build_count": len(all_runs),
            "program_run_count": len(all_runs),
            "median_wall_time_ms": statistics.median(
                run["wall_time_ms"] for run in all_runs
            ),
            "total_peak_resident_kib_sum": sum(
                run["peak_resident_kib"] for run in all_runs
            ),
            "median_peak_resident_kib": statistics.median(
                run["peak_resident_kib"] for run in all_runs
            ),
            "total_bytes_written": sum(
                run["bytes_written"] for run in all_runs
            ),
            "total_output_size_bytes": sum(
                run["output_size_bytes"] for run in all_runs
            ),
        }
        payload["notes"] = [
            "bytes_written is ru_oublock * 512 as reported by GNU time: a "
            "block-accounting estimate of bytes the child wrote, not the size "
            "of the produced artifacts.",
            "output_allocated_bytes is du -sk style allocated space for the "
            "run's output directory.",
            "aggregate counts and totals are derived from the run records in "
            "this report (the workloads list, which sorts after these notes in "
            "the JSON): build_count counts builds, total_bytes_written sums "
            "the per-run ru_oublock estimates, total_output_size_bytes sums "
            "the exact artifact sizes and total_peak_resident_kib_sum sums the "
            "per-run peak RSS values. None of those totals is a disk figure.",
            "Every build must exit 0 with empty stdout and stderr and leave "
            "exactly one expected file, and every program's exit status, "
            "stderr and stdout must match the expected value; those are "
            "behavior checks, not performance thresholds.",
        ]

        # Write the raw report first: the measurements already happened, so
        # a later defect in the human-readable summary must not destroy the
        # per-run evidence this script exists to produce.
        if json_path is not None:
            write_text_atomic(
                json_path, json.dumps(payload, indent=2, sort_keys=True) + "\n"
            )
        if summary_path is not None:
            try:
                write_summary(summary_path, payload)
            except Exception as error:  # noqa: BLE001 - report, never hide
                detail = "summary generation failed: %s: %s" % (
                    type(error).__name__,
                    error,
                )
                sys.stderr.write(
                    "reef measurement: %s (raw report retained at %s)\n"
                    % (detail, json_path if json_path else "no --json path")
                )
                if json_path is None:
                    raise
                return 1
        print(
            "measured %d builds across %d workloads"
            % (payload["aggregate"]["build_count"], len(workload_names))
        )
        return 0
    finally:
        if not args.work_dir:
            shutil.rmtree(work_root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
