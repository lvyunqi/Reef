# Writing and repairing M1 programs

Use this guide with the [M1 specification](spec/README.md). Each example
links to an input used by the compiler suite. Builds run in CI.

## Choose a program close to the task

| Task | Example | Rules worth reading |
| --- | --- | --- |
| Print a line | [hello.rf](../compiler/tests/fixtures/hello.rf) | [Grammar](spec/grammar.md) `REQ-011` to `REQ-014` and [I/O](spec/io.md) `REQ-060` to `REQ-064` |
| Write a function that calls itself | [fib.rf](../compiler/tests/fixtures/fib.rf) | [Semantics](spec/semantics.md) `REQ-031` to `REQ-034` and `REQ-037` |
| Bind, shadow or update a name | [Scope and mutation tests](../compiler/tests/e2e.rs) | [Semantics](spec/semantics.md) `REQ-023` to `REQ-026` |
| Reason about effects in operands | [order.rf](../compiler/tests/fixtures/order.rf) | [Grammar](spec/grammar.md) `REQ-015` and `REQ-016`, [arithmetic](spec/arithmetic.md) `REQ-057` |
| Check an integer boundary | [int_bounds.rf](../compiler/tests/fixtures/int_bounds.rf) and [div_zero.rf](../compiler/tests/fixtures/div_zero.rf) | [Arithmetic](spec/arithmetic.md) `REQ-050` to `REQ-058` |

Start with one file and a parameterless `fn main()`. Use `Int` or `Bool`
for data, `let mut` for reassignment and a boolean expression for each
condition. In M1, string literals belong directly in `print` arguments.
Check the [scope limits](spec/conformance.md#out-of-scope-for-m1-non-goals)
before introducing imports, collections or an error type.

For [order.rf](../compiler/tests/fixtures/order.rf), predict the lines
`one`, `two`, `three` and `7`. Multiplication binds more tightly than
addition. Function calls still happen left to right. Moving a call while
simplifying an expression can change the output or the first trap.

## Run the guide's task set

The table below is the repeatable task set for this guide. Each row names a
fixture, the standard output the M1 contract requires where the program
builds and runs, and the compiler test that produces it in CI. Run the
fixture with the [build command](spec/cli.md) and compare your output with
the row; a row whose expected column starts with `No stdout` defers to the
named test instead. Then read the named test for the rule and its control
cases. Every fixture lives in `compiler/tests/fixtures/` and every test in
`compiler/tests/e2e.rs` or `compiler/tests/diagnostics.rs`.

| Task | Fixture | Expected stdout | CI evidence |
| --- | --- | --- | --- |
| Print one line | `hello.rf` | `hello\n` | `tests/e2e.rs::hello_fixture_prints_hello` |
| Recurse through a call | `fib.rf` | `fib(30) = 832040\n` | `tests/e2e.rs::fib_fixture_prints_fib_30` |
| Observe evaluation order across a fold | `order.rf` | `one\ntwo\nthree\n7\n` | `tests/e2e.rs::req_057_evaluation_order` |
| Reproduce the whole `Int` arithmetic surface | `arith.rf` | `5\n-3\n42\n3\n-3\n-3\n3\n1\n-1\n1\n-1\n` | `tests/e2e.rs::req_053_add_sub_mul` |
| Print the `Int` extremes and compare them | `int_bounds.rf` | `9223372036854775807\n-9223372036854775808\ntrue\ntrue\ntrue\n` | `tests/e2e.rs::req_050_int_representation` |
| Run the boolean and comparison surface | `bools.rf` | `true\nfalse\ntrue\ntrue\ntrue\nfalse\ntrue\ntrue\nfalse\nfalse\ntrue\ntrue\n` | `tests/e2e.rs::req_059_comparisons_never_trap` |
| Format every printable form | `print_cases.rf` | `text\nabc\n0\n-1\n1234567890123456789\ntrue\nfalse\nn=42 ok=true\n\n` | `tests/e2e.rs::req_061_print_formatting` |
| Read escaped bytes back | `print_bytes.rf` | No stdout claim; the test compares the exact bytes | `tests/e2e.rs::req_062_print_bytes` |
| Watch output survive a trap | `div_zero.rf` | `before\n` | `tests/e2e.rs::req_064_output_before_trap` |
| Repair a rejected program | `err_type_mismatch.rf` | No stdout; the build is rejected with `E1101` at 3:19 | `tests/diagnostics.rs::type_mismatch_golden` |

A row whose expected column starts with `No stdout` makes no stdout claim;
the named test defines what happens instead. Every other row gives the exact
bytes the named test asserts for that fixture, with `\n` for a line feed. If
the two disagree, the test is authoritative and the guide is wrong: report
it as a defect in the guide rather than changing the test.

`repo-checks` enforces the table from the Rust source text. For a row that
gives expected bytes, it tokenizes the named test, binds the fixture to the
loader call that passes it in the test's own lexical block, and reads the
assertion on that same result variable until it is rebound, so a trap
fixture cannot borrow the stdout of a later successful run and a shadowing
binding in an inner block is not taken for the outer one. The ownership
model is lexical: it binds a simple `let` initializer and shadows a
pattern `let`, splits a conditional or loop header from its body by whether
the header expression has a completed value, keeps a `match` arm's guard
out of the pattern bindings so it reads the outer scope for names the pattern
does not bind, ends a binding at an assignment target (a plain or field write,
an index place, or a grouped or destructuring tuple/array target), walks a
`let` chain left to right so a binding applies to later conjuncts and the
body, and credits a loader only when its call is the whole initializer. A raw
identifier (`r#name`) binds and compares as the plain name `name`, and both
scanners read the same versioned Unicode XID table from
`scripts/xid_ranges.txt` and a block tail after a control statement as the
literal value.
Forms outside these handled shapes can still receive credit, so the scan is
a lexical check rather than a proof. It decodes the
test's literal with the M1 escapes only and requires the row to match it
byte for byte, so a wrong value, a missing line, an extra byte or an
unsupported escape fails the job. The asserted stdout must be one whole
string literal, possibly wrapped in redundant parentheses or a block's tail
expression; a literal that is only part of a larger expression is not
creditable evidence. A `No stdout` row must name a test whose own body
passes its fixture to a loader helper (`build_and_run_fixture`,
`copy_fixture` or `check_golden`) at its name slot; a loader whose name
slot is not a whole literal makes the body untrusted here, and the Rust
traceability check marks a body with an unsupported loader call as unusable
as well; only this check tracks which assertion literal belongs to the
loaded result. It does not require an assertion on that
load, because the row's test defines what happens instead. What counts as
evidence is a supported source pattern, not proof of execution: the scan
reads the test body's own code and does not look inside nested functions,
closures, `async` futures, `if false` branches or macro token trees, where
a call is deferred or never runs. It also fails when a named fixture or
test stops existing, when a named test is no longer declared, when fewer
than eight rows remain, or when a row is malformed. It does not build
anything; the named tests do that in the `compiler` job.

## Classify a failure

The command surface is [specified here](spec/cli.md). A build and the
program it produces are separate processes. Record which process ran,
its arguments, status and both output streams.

| Process and status | Interpretation | Next action |
| --- | --- | --- |
| Compiler 2 | Invalid invocation | Check arguments and usage before editing source |
| Compiler 1, source diagnostic | First lexical, syntax or semantic error | Match the code and location in the [registry](spec/diagnostics.md) |
| Compiler 1, single driver error | Input, output, host, backend, linker or internal failure | Read the driver message and check the stage order in `REQ-077` |
| Successful build | Silent success with status 0 | Check the new program's behavior separately in CI |
| Program 70 | Arithmetic trap | Inspect the operator, operands, preceding effects and trap location |

Only source diagnostics use the JSON envelope under `--error-format=json`.
Read `diagnostics[0]`. The line and column are one-based as defined by
[lexical.md](spec/lexical.md) `REQ-002`. Match the code and position.
The message, reason and help provide context and their wording can change.
An executable at the output path after a failed build may be an older one.

## Repair a mismatch without changing the task

In [err_type_mismatch.rf](../compiler/tests/fixtures/err_type_mismatch.rf),
`let a: Bool = 1;` yields `E1101` at line 3, column 19. The
[type_mismatch_golden test](../compiler/tests/diagnostics.rs) checks the
report. [Semantics](spec/semantics.md) `REQ-020` and `REQ-023` explain why
the initializer fails.

If the program needs a flag, preserve the annotation and supply a boolean
such as `true`. If it needs to print the number `1`, preserve the initializer
and use `Int`. Both choices can type check. The expected output decides
between them. Keep the failing fixture intact and test the desired result
in a separate case.

Repairing this fixture is an exercise for you, not a checked result. The
table's diagnostic row stops at the rejected build, and no test in the suite
builds either of the two edits above. Verify your repair with
`reef build` and run the program you keep.

For a nested error, check the enclosing operator, condition, call or return
type before accepting a suggested edit. Include a case where the same
expression appears in a different context. A useful repair report links the
original diagnostic, the rule, the intended output and the new CI result.
