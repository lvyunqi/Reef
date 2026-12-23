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

For a nested error, check the enclosing operator, condition, call or return
type before accepting a suggested edit. Include a case where the same
expression appears in a different context. A useful repair report links the
original diagnostic, the rule, the intended output and the new CI result.
