# Command line and build pipeline

Normative requirements in this document use identifiers `REQ-080` to
`REQ-089`.

## Invocation

**REQ-080.** The compiler is a single executable named `reef`. M1 defines two
subcommands:

```text
reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]
reef --version
reef --help
```

`reef build --help` prints the one-line build usage
`usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]`.
`reef --version` prints a single line `reef <version>` where `<version>` is
the package version. `reef --help` prints a three-line usage summary: a
first line `usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]`
followed by `       reef --version` and `       reef --help`.
`--edition=m1|m2` selects one language profile for the whole invocation:
`m1` is the frozen M1 slice and is the default when the option is absent;
`m2` selects the M2 profile adopted by
[RFC 0008](../rfcs/0008-m2-library-and-client.md). A stage keeps the M1 rule
until an M2 rule has its own recorded decision: today the M2 edition accepts
one trailing comma in a nonempty parameter list or call argument list
([RFC 0007](../rfcs/0007-language-consistency-pass.md) `REQ-006`), requires
the semicolon on `return`, `break` and `continue` directly before `}`
(`REQ-003`), rejects a comparison operator that is the direct operand of
another comparison without parentheses (`REQ-004`, `E0206`), rejects a
`let` whose name is already bound in the same block or shadows a parameter
(`REQ-005`, `E1009`), rejects a non-unit value discarded implicitly by
an expression statement or a discarded block tail and accepts the explicit
`discard expr;` statement that consumes it (`REQ-002`, `E1112`, with
`E1105` for a unit expression and `E1111` for a `print` expression), and
makes `if` and blocks expressions in every value position (`REQ-001`,
with `E1113` for a missing `else`, `E1114` for a branch of another type
and `E1105` for a block in a value position that produces no value), and
treats parentheses as grouping only (`REQ-011`: a parenthesised `print` or
call is an expression statement and a parenthesised string literal is still
a direct `print` argument), and supports nominal records
([RFC 0006](../rfcs/0006-m2-records-variants-matching.md) `REQ-001`,
`REQ-006`, `REQ-007`, accepted for the M2 edition on 2026-12-30):
`record Point { x: Int, y: Int }` declares a record type, `Point(x: 1, y: 2)`
constructs one by naming its fields in declaration order, and `p.x` reads a
field (so `record` is a reserved word and `.` is lexed as a token under
`m2`, with record codes `E1010` to `E1014` and `E1115` to `E1121`, plus
`E1108` for printing a record) and closed sums, `Option<T>` and exhaustive
`match` (RFC 0006 `REQ-002` to `REQ-005` and RFC 0007 `REQ-009`, accepted for
the M2 edition on 2026-12-30: `variant V { A, B(Int) }`, constructors
`V::A`/`V::B(3)`, `Option::Some(v)`/`Option::None` with an expected `Option<T>`,
and `match` with `::` and `=>` tokens, with codes `E1015` to `E1021` and
`E1122` to `E1129`), plus built-in `Result<T, E>` on function returns and
postfix `?` propagation (accepted on RFC 0006 for step 08 on 2026-12-30,
with codes `E1130` to `E1136`), plus single `Copy`-bounded function type parameters `fn name<T: Copy>(...)` (RFC 0006 step 10 decision, with codes `E1137` to `E1140`). Thus `fn f(a: Int,) {}`, `f(1,)`,
`discard one();`,
`let x = if true { 1 } else { 2 };`, `let x = { 1 };`,
`(print(1));`, `print(("x"))` and
`record P { x: Int }\nfn main() { let p = P(x: 1); print(p.x); }` are accepted
under `m2` only (the semicolon form `return 1; }` is accepted in both
editions), while `return 1 }` (`E0201`), `a == b == c` (`E0206`),
`let x = 1; let x = 2;` (`E1009`), `one();` where `one` returns
`Int` (`E1112`), `let x = if true { 1 };` (`E1113`),
`if true { 1 } else { false }` where `Int` is required (`E1114`),
`let x = { };` in a value position (`E1105`), `discard g();` where `g`
returns no value (`E1105`), `discard` or `record` used as a name (`E0201`),
`discard one()` without `;` (`E0201`), `variant V { A }` (`E0201` in `m1`) and `.` (`E0101` in `m1`) are
edition-specific as listed; every other rule and every diagnostic is shared. Any
other value, a repeated option, or a bare `--edition` without `=value` is a
usage error. Both exit with
status 0 when the text can be written; if standard output rejects the write or
has an unusable descriptor or handle at the point the process starts (for
example a descriptor opened read-only, a Windows handle that is 0, or a
descriptor the operating system or runtime did not make usable), the failure
is reported as a one-line driver error on standard error and exits with
status 1 (REQ-077, REQ-086). On Unix a descriptor closed before exec may have
been reopened on `/dev/null` by the runtime before this program starts; such
a write succeeds and the command exits 0. `--help` and `--version` take no
further arguments: an argument after them (including a path or option) is a
usage error. `reef build`
accepts `--help` after other build arguments (options or the input path), but
no argument may follow it.
With no arguments, `reef` is a usage error (REQ-085).

**REQ-081.** `reef build` takes exactly one input path. The path is used in
diagnostics and trap messages, escaped in text output as
[diagnostics.md](diagnostics.md) `REQ-090` describes. If `-o` is omitted the output path
is `a.out` in the current directory. If `-o <output>` is given, the program is
written to `<output>`; an existing file at that path is replaced only after a
successful link and failed builds leave it untouched. Both `-o <path>` and
`-o<path>` are accepted, and the option may appear before or after the input
path. Options and the input path may be interleaved.

The output path MUST NOT name the same file as the input path — compared by
device and inode on Unix, so relative spellings, hard links, and symbolic
links to one file are caught. On a host without device/inode metadata the
compiler compares canonical paths, which catches relative spellings and
symbolic links but not hard links; that difference is a known gap of the
unsupported hosts (conformance.md, REQ-083), not a relaxation of REQ-081 on
Unix. Such a build is refused with a driver error before the source is read
(REQ-077), leaving the input untouched. On Unix an
existing output that is a directory, FIFO, socket, or device node is refused
with a driver error instead of replaced; an existing regular file is
replaced, and a symbolic link is replaced as the link itself, so its target
is not written.

**REQ-082.** `--error-format=text` is the default. `--error-format=json`
selects the JSON diagnostic form ([diagnostics.md](diagnostics.md) `REQ-074`).
Any other value is a usage error. The option may appear before or after the
input path, and applies to every diagnostic of the build.

**REQ-083.** The only supported host and target is Linux x86-64 with a
System V ABI and a system C compiler available as `cc` (the GNU toolchain on
GitHub Actions `ubuntu-latest`). On any other host the compiler reports a
driver error and exits with status 1. The host is checked after the source
has been read, parsed, and checked, so a source error is reported on every
host (REQ-077). The produced program is a native executable and does not need
the `reef` binary or the source file at run time.

## Pipeline

**REQ-084.** `reef build` runs these stages in order: read the source file;
lex it into tokens; parse the tokens into an abstract syntax tree; check
declarations and types while lowering to a typed intermediate form; generate
machine code and an object file with Cranelift; and link the object file into
an executable with the system linker driver `cc`. The host and backend are
checked after checking and before generation (REQ-083). Any failure in a
stage ends the build with the diagnostic or driver error defined for that
stage ([diagnostics.md](diagnostics.md) `REQ-077`). The compiler MUST NOT
execute the compiled program during a build.

**REQ-085.** Usage errors are reported before any stage runs. A usage error
writes `error: <message>` and a usage line to standard error and exits with
status 2. Usage errors are: no subcommand or arguments; an unknown subcommand;
an unknown option; a missing value for `-o`; an unknown value for
`--error-format`; an unknown value for `--edition`, a bare `--edition`
without `=value`, or a repeated `--edition`; zero or more than one input
path; a second `-o` or
`--error-format`; `--` followed by anything other than one path; an argument
that is not valid UTF-8; and an argument after `--help` or `--version`. A path
beginning with `-` is not accepted in M1. An error line is `error: <message>`
followed by the usage text: three lines for an error in the top-level
command line, and the single build usage line for an error inside `reef
build`. A non-UTF-8 argument is assigned to the command line the first
argument selects: with `build` as the first argument the error uses the
single build usage line, wherever the bad argument appears, and otherwise
the three-line top-level summary.

**REQ-086.** Exit statuses: 0 for a successful build (or `--help` /
`--version` when its text is written); 1 for a failed build, including a
diagnostic, an unreadable input file, a link failure, or a failure to write
`--help` / `--version` output to standard output; 2 for a usage error; 70
for a compiled program that traps at run time. A failure to write a usage
error, driver error, or diagnostic to standard error does not change the
status that error would exit with (REQ-077). Any other status is outside
this specification.

**REQ-087.** A successful `reef build` writes no standard output and no
standard error, and writes the executable at the output path with its
executable permission bit set. The object file is an intermediate and MUST be
removed before the build exits. On a failed link the partially written output
is removed if the compiler created it. The compiler leaves no other files in
the working directory.

After the linker exits with status 0, the compiler checks the linked file
statically, without executing it (REQ-084), before it is committed. It MUST
be a regular file of at least 64 bytes that starts with a complete 64-byte
Elf64_Ehdr for Linux x86-64: the ELF magic, 64-bit little-endian class,
ident version 1, `e_version` 1, `e_ehsize` 64, `e_machine` x86-64, and
`e_type` `ET_EXEC` or `ET_DYN`. The file MUST have a program header
table of at least one 56-byte entry that lies inside the file, and the table
MUST NOT exceed 65536 bytes (the largest table Linux accepts). The table MUST
start at or after the end of the 64-byte ELF header (`e_phoff` of at least 64),
so it cannot overlap the file header: this is Reef's own static screening
condition, not a kernel requirement, and a table that starts at offset 0 or
otherwise inside the header is refused even when it would fit in the file.
Every segment with a non-zero `p_filesz` (any program header, not only
`PT_LOAD`) MUST
lie inside the file: `p_offset + p_filesz` must not overflow and must not
exceed the file size. At least one `PT_LOAD` MUST have a non-zero file size
that does not exceed `p_memsz`. The entry point `e_entry` MUST lie inside an
executable `PT_LOAD` segment that has non-zero file size: `p_vaddr` added to
`p_memsz` must not overflow, and `e_entry` must be at least `p_vaddr` and
less than that sum. A `PT_INTERP` MUST have a file size of at least 2 bytes
and at most 4096 bytes, its first byte MUST NOT be NUL, and its last byte
MUST be the NUL terminator. Bytes between the first and the last MAY be
anything: the kernel reads the loader path up to its first NUL but requires
only the segment's last byte to be NUL, so zero padding and bytes after
an earlier NUL are accepted (for example `/lib/ld.so\x00`, zero-padded
to the segment size, and `/lib/ld.so\x00X\x00`). A
20-byte prefix, a truncated header, a relocatable `ET_REL` object, a
program header table longer than 65536 bytes, a `PT_LOAD` whose file size
exceeds its memory size, an entry point outside every executable loadable
segment, a `PT_INTERP` that is empty, shorter than 2 bytes, longer than 4096
bytes, starts with NUL, or does not end with NUL, a program header table that
starts inside the ELF header or lies outside the file, or any segment that
points past its end therefore fails. A linker that reports success without such a file is a link
failure (REQ-077): the build exits with status 1 and the previous output
keeps its bytes and permissions, so an empty or obviously invalid product
never replaces a working program. The intermediate object file is removed
explicitly before the rename; if removing it fails, the build fails with a
driver error and the previous output is untouched. Entry points besides the
candidate output that a linker left inside the scratch directory (extra
files, directories, whether or not their owner write bits were removed) are
removed before the output is committed; if anything still remains, the build
fails before the rename and the driver error names the remaining entry, so a
successful build leaves no other files or directories behind.
On any earlier failure of
the link stage, the temporary files and the scratch directory are removed
explicitly; when a tool changed the scratch directory's own permissions so
that removal first fails, the compiler restores the owner's access bits on
that directory and tries again, and if a file still cannot be removed the
driver error names what remains on the same line. A removal error for a
temporary file is reported only when that file is still present after the
directory removal is tried; when the directory is gone, nothing remains and
the earlier file error is dropped. After the rename commits
the new output, a failure to remove the now-empty scratch directory is
ignored, because the output is already in place.

**REQ-088.** The build is deterministic for a given source text, input path,
compiler version, target instruction set, and toolchain: given the same
inputs, the generated machine code and object-file bytes are identical, and
do not depend on the clock, process ids, or the environment above the
executable path. The input path is one of the inputs because a runtime trap
message in the object contains the path given to `reef build`, escaped when
it contains a backslash, line feed, or carriage return (REQ-056, REQ-090);
two different spellings of one file may therefore produce different
objects. The target instruction set is one of the inputs because
the backend selects the CPU features of the host it runs on. The
specification makes no requirement on the exact bytes of the ELF file, which
the system linker may vary.

**REQ-089.** M1 has no incremental mode, no `reef run`, no JIT, no
optimisation flags, no cross-compilation flags, and no environment variables
that change compilation. Unrecognised options are usage errors rather than
being ignored. The only option beyond `-o` and `--error-format` is
`--edition=m1|m2`, documented under `REQ-080`.

## Reproducing in CI

The only supported way to build and test Reef is the `compiler` job of the
GitHub Actions workflow in `.github/workflows/ci.yml`. It builds the workspace
and runs the test suite on `ubuntu-latest`. A contributor reproduces any
result by pushing a branch and reading the job log of the pull request; local
builds are not part of the project's evidence. The reproduction sentence
required for M1 is: "CI builds `reef` on Linux x86-64 and runs the end-to-end
suite, which compiles, links, and executes `hello.rf` and `fib.rf` and checks
that they print `hello` and `fib(30) = 832040`."
