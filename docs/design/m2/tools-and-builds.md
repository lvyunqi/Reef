# M2 modules, tools and build costs

[Design 0004](../0004-m2-library-and-client.md) · Draft for review.
All commands below are proposed interfaces. The
[current command line](../../spec/cli.md) supports only M1. Public tool
changes and storage policy need an owner decision before implementation.

## Module identity

An invocation names one root source. The root directory is its containing
directory. A logical module ID is the exact identifier in the file stem.
`import quantity;` loads sibling `quantity.rf`. Require a valid identifier
stem and match the filename exactly. Imports cannot contain separators,
relative segments, aliases or wildcards. Require regular files within the
root, reject a symlink module and reject two IDs for the same physical
file. Keep the input spelling for root diagnostics. Derive sibling display
paths from that spelling. Snapshot each source once per invocation.

Discover by depth-first traversal in written import order. Parse a file
before following its imports. A repeated import in the same file fails at
the second name. A gray edge reports a cycle with the ordered path.
Already completed dependencies are shared. Use postorder for checking and
object order. Missing modules are import diagnostics at the import name.
An existing file that cannot be read has a driver error. A graph with two
failing siblings reports the first in this order on both a hit and a miss.

Access another module through a direct import and a qualified name.
No implicit re-exports. A plain declaration or record field is private to
its module. A `pub variant` exports every case. Its payload types and all
constituents of exported signatures and public fields have to be visible.
A private field can hide its own type. Changing that field can still change
the owner's layout and invalidate code generation. A build has one `main`
in the root with the M1 entry signature. Imported modules cannot declare
`main`. A check or inspection root may itself be a library with no entry.

## Proposed commands

| Form | Successful behavior |
| --- | --- |
| `reef build --edition=m2 main.rf [-o path]` | Check, generate and link. Silent success. Protect every graph input from output replacement. |
| `reef check --edition=m2 quantity.rf` | Validate the graph with the same front end. No executable, object, linker or program execution. |
| `reef inspect --edition=m2 main.rf --symbol=quantity::parse_quantity` | One UTF-8 JSON response on stdout, ending with LF |
| `reef fmt --edition=m2 main.rf` | Canonical bytes for this file on stdout. Never write the source. |
| `reef fmt --edition=m2 main.rf --check` | No output for canonical bytes. Drift reports the file to stderr and exits 1. |
| `reef test --edition=m2 main.rf [--list] [--filter=quantity::zero]` | Discover, select and optionally execute qualified test cases |

Explicit edition selection applies once per invocation. With no selection,
retain the M1 command set. Reject unknown or repeated options and edition
mixing as usage errors. Keep `--error-format=text|json` for build and
check with the same single-error text and JSON rendering. File and usage
errors remain separate. Exit 0 on success, 1 on failed checks, builds,
formatting or tests and 2 on invalid arguments. A program trap is 70 in
the child. Never execute code during compilation, inspection or discovery.

### Inspection and source revisions

A complete response to the sample query could have the shape below.
Digest strings are abbreviated placeholders in this illustration.
`declaration` is the one-based position of the function name in
[the sample file](quantity.rf.txt).

```json
{
  "schema": "reef.inspect/1",
  "status": "complete",
  "revision": "<graph-digest>",
  "symbol": "quantity::parse_quantity",
  "declaration": { "file": "quantity.rf", "line": 14, "column": 8 },
  "parameters": [{ "name": "text", "type": "Str", "mode": "read" }],
  "returns": "Result<quantity::Quantity, quantity::ParseError>",
  "errors": ["quantity::ParseError::InvalidDigit", "quantity::ParseError::OutOfRange"],
  "effects": "unknown",
  "unknown": [],
  "edits": []
}
```

Version 1 includes each field above. `status` is `complete`, `partial` or
`unavailable`. Unknown fields carry JSON null and appear in `unknown`
as field paths. An empty list is a known empty answer. `effects` remains
the literal `unknown` until an effect system exists. Declaration-order
arrays preserve source order. A partial result from a recoverable body
error may identify a parsed signature. An ambiguous or missing declaration
is unavailable. Both incomplete statuses exit 1 with a JSON response and
no edits. Input or usage failures emit no query object. An unrecognized
major schema cannot authorize an edit.

Define the revision as the SHA-256 digest of a canonical length-prefixed
sequence of edition, tool schema version, root ID and sorted graph entries
(logical ID, display path, raw file bytes). Use big-endian u64 lengths and
UTF-8 for string fields. Mark unresolved entries explicitly in a partial
graph. This identifies the source snapshot, independently of a Git commit.
Never supply an old signature as complete when its module failed to parse.

The optional repair experiment uses entries with a target file, start and
exclusive end byte offsets, replacement UTF-8 text, the graph revision
and applicability. A client recomputes the graph revision, validates
ordered nonoverlapping ranges on UTF-8 boundaries, rejects ambiguous
same-offset insertions and applies the group in descending offset order
to an in-memory copy. Recheck the snapshot before publishing. Any failure
discards the entire proposed group. A second edit in another module can
make the first one stale. Ship v1 inspection with `edits: []` until a
separate public edit-schema decision. Keep internal repair tests active.

### Formatting and test discovery

Preserve trivia and token spans. Use LF, four-space indentation, one final
newline and a 96-column target counted in Unicode scalar values. Break
lists at commas, prefer a trailing comma on multiline lists, and keep
line comments attached to their token or standalone line. Do not reflow
literals, split identifiers or reorder imports or fields. Preserve
grouping required by comparison validity. Format only syntactically valid
sources. Verify parse-tree equivalence ignoring trivia and optional
commas, a stable second pass, and equal output or cause on executed
fixtures. Compare trap spans through the corresponding formatted operator,
since layout changes source coordinates.

`test zero { ... }` declares a unit test with module-private access.
A test may use the test-only intrinsic `assert(expr)` with a Bool operand.
A false assertion reports the test name and source location and ends that
test. Test names are unique per module. Exclude test bodies from ordinary
builds. Check them in test mode, including `--list`. List one qualified ID
per LF in ascending UTF-8 byte order. The optional filter is exact. An
unmatched filter is a failure. Execute each selected case in a fresh
process, capture its streams and continue after a failure. Print `ok ID`
or `failed ID` in discovery order. Include captured failure output and
the child status on stderr. The test driver fails if any case fails.
Keep a timeout in the CI harness and count timeouts as failures.

For example, adding this declaration to the proposed library contributes
exactly one discoverable ID, `quantity::zero`. Changing the expected value
to 1 makes both the filtered and full runs fail at the same assertion.

```text
test zero {
    match parse_quantity("0") {
        Result::Ok(q) => { assert(value(q) == 0); },
        Result::Err(error) => { assert(false); },
    }
}
```

## Separate compilation

First collect a clean reference with independent module objects and one
runtime object. An explicit candidate `--cache-dir=DIR` enables reuse for
M2 build or check. Without it there are no persistent intermediate files.
Do not create a cache on M1, formatting or inspection paths.

An export summary has a semantic component and a layout component. The
first serializes stable IDs, visible fields in order, accessible constructors,
all exported cases and payloads, Copy classification, public signatures,
modes, bounds, result domains and transitively referenced public types.
The second includes private field layout, sizes, alignments, tag order,
calling convention, drop policy and runtime ABI. Source positions live in
a separate index keyed to exact source bytes. A moved declaration updates
positions without changing its meaning. Never serialize raw arena IDs,
addresses or randomized hash iteration order.

| Stage | Required key inputs | Reuse policy |
| --- | --- | --- |
| Parse | Edition, grammar version, path and exact source bytes | Retain trivia only with the exact source |
| Check | Parse key, compiler rule version, test mode and ordered dependencies' semantic summaries | Save only successful complete typed bodies. Resolve external references by stable ID. |
| Layout | Type identities, representation version, target and dependency layouts | Recompute on private layout changes, including limits and drop facts |
| Generate | Typed body, layout keys, compiler, target triple, CPU features, options, trap paths and runtime version | Rebuild affected objects. Keep imports free of source-local IDs. |
| Specialize | Generic definition, normalized body, paths and operation locations, concrete types, referenced helper identities and layouts | Invalidate dependent instances even if the public signature is unchanged |
| Link | Ordered objects, runtime, system driver and external libraries | Always relink for a requested build in this slice |

Use a compiler build identity tied to the actual compiler binary and
serialization version. On a check hit, reconstruct layout-sensitive
decisions and verify references before generation. Keep a source-local
diagnostic or source position out of portable summaries. A driver can
perform a check without object generation. A malformed cache does not
change which source error wins.

| Single edit from a clean v1 graph | Library | Client | Observable comparison |
| --- | --- | --- | --- |
| No change | Reuse | Reuse | Same objects, link again, same v1 lines |
| Private range guard | Check and generate | Reuse checks and object | All v1 lines |
| Private field changes size | Recompute layout | Reuse checks only if semantic summary unchanged, regenerate affected callers | New layout matches clean run |
| Add `Empty` to `ParseError` | New case set | Recheck, fail at inner match | Same diagnostic as clean. Old executable survives. |
| Add the missing arm | Reuse library | Check and generate | Exactly one v2 line changes |
| Edit a generic body | Rebuild defining body | Rebuild dependent instances | Concrete equivalent for unchanged behavior |
| Change source path or CPU features | Recompute affected keys | Recompute affected keys | Same trap path and objects as a clean build on those inputs |

### Disk budget and recovery

Propose a 128 MiB retained-data limit per explicitly selected workspace
cache. It is a starting budget for experiments. Report temporary peak
separately. Use a dedicated version subdirectory with a compiler-owned
marker. Never evict user outputs, parent directories or unrelated files.
Validate version, declared lengths, key and content digest before reuse.
Trust only compiler-owned local caches. Checksums detect damage and do
not authenticate another writer.

Publish a complete entry by temporary sibling and rename under a writer
lock. Evict least recently used complete entries first with stable-key
tie breaks. Pin active readers. If the lock is busy, space is unavailable
or an entry exceeds the budget, compile without storing. On interruption
ignore temporary files and reclaim only owned abandoned entries on the
next locked maintenance pass. Cover simultaneous writers, truncated
entries, eviction and a read-only cache. Keep normal source, object and
link errors visible. Never treat a cache write as final executable commit.

### Measurement decisions

Use [the existing build guide](../../development/builds.md) for Cargo,
including its separate 512 MiB dependency-archive limit. Keep Rust debug
settings, dependencies, test build and job time separate from Reef costs.
For the Reef graph measure clean, populate, warm, private edit, public edit,
failed rebuild and repaired client. Add a generated many-client graph
as a separate workload. Preserve compiler binary, target, root spelling
and file system within each comparison.

For each run save input revision, changed IDs, runner and toolchain,
phase times, hit and miss reasons, peak RSS, bytes read and written,
retained and peak disk, object count and bytes, link time, executable size,
program observations and CI URL. Compare medians and ranges over at least
five comparable runs with alternating order. For unchanged and private edits
require zero client rechecks on an intact warm cache. Require no stale
hits and no behavior differences. Retain optional reuse only if the
median warm user build improves on the same workload without exceeding
the storage limit. Publish a slowdown or inconclusive result as such.
