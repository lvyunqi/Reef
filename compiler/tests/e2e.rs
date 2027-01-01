//! End-to-end tests: compile a program with `reef build`, run the result, and
//! check its standard output, standard error, and exit status.
//!
//! Every program in this file is compiled, linked, and executed for real. The
//! backend and the system linker are only available on Linux x86-64, so each
//! test returns early on any other host instead of failing.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod quantity;
mod support;

use std::fs;

use support::*;

/// Returns whether the backend and linker are available on this host.
fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// Returns from the calling test when the host has no supported backend.
macro_rules! require_linux {
    () => {
        if !supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

/// Builds and runs `source`, returning the run.
fn run_source(tag: &str, source: &str) -> Run {
    build_and_run_source(tag, source)
}

/// Asserts that a run exited with `status` and printed exactly `stdout`.
fn assert_ran(run: &Run, status: i32, stdout: &str) {
    assert_eq!(run.status, status, "stderr:\n{}", run.err());
    assert_eq!(run.out(), stdout);
    assert_eq!(run.err(), "");
}

/// Asserts that a run trapped with exactly `trap` on standard error.
fn assert_trapped(run: &Run, stdout: &str, trap: &str) {
    assert_eq!(run.status, 70, "stderr:\n{}", run.err());
    assert_eq!(run.out(), stdout);
    assert_eq!(run.err(), trap);
}

// The two programs the specification names in its reproduction sentence.

#[test]
fn hello_fixture_prints_hello() {
    require_linux!();
    let run = build_and_run_fixture("hello.rf");
    assert_ran(&run, 0, "hello\n");
}

#[test]
fn fib_fixture_prints_fib_30() {
    require_linux!();
    let run = build_and_run_fixture("fib.rf");
    assert_ran(&run, 0, "fib(30) = 832040\n");
}

// REQ-011: the entry point is the function named `main`.

#[test]
fn req_011_entry_point_is_main() {
    require_linux!();
    let source = concat!(
        "fn helper() {\n",
        "    print(\"helper\");\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(\"main\");\n",
        "}\n",
    );
    let run = run_source("req011", source);
    assert_ran(&run, 0, "main\n");
}

// REQ-005, REQ-011: names are case-sensitive and may use Unicode letters; the
// lexer, the name resolution, the emitted symbols, and the entry-point choice
// must agree. Functions spelled with different cases are separate functions,
// and only the name `main` is the entry point.

#[test]
fn req_005_names_are_case_sensitive() {
    require_linux!();
    let source = concat!(
        "fn Reef() -> Int { 1 }\n",
        "fn REEF() -> Int { 2 }\n",
        "fn reef() -> Int { 3 }\n",
        "fn WENQQ() -> Int { 4 }\n",
        "fn main() {\n",
        "    print(Reef());\n",
        "    print(REEF());\n",
        "    print(reef());\n",
        "    print(WENQQ());\n",
        "}\n",
    )
    .replace("WENQQ", "温度٢");
    let run = run_source("req005-case", &source);
    assert_ran(&run, 0, "1\n2\n3\n4\n");
}

// REQ-011: a program that defines only `Main` has no entry point, and the
// missing-main error is reported at line 1 column 1 like any other.

#[test]
fn req_011_main_is_case_sensitive() {
    require_linux!();
    let source = concat!(
        "fn Main() {\n",
        "    print(\"not the entry point\");\n",
        "}\n",
    );
    let dir = TempDir::new("req011-case");
    let input = write_source(&dir, "case.rf", source);
    let run = reef(&dir, &["build", &input, "-o", "prog"]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(
        run.err(),
        "case.rf:1:1: error[E1005]: the program has no `main` function\n  = reason: a Reef program starts executing at the function named `main`, and this file does not define one.\n  = help: add `fn main() { }` at the top level of the program.\n"
    );
    assert!(!dir.join("prog").exists());
}

// REQ-007: a literal with leading zeros denotes its decimal value, not an
// octal or other reading. The lexer test covers the token; this covers the
// value the program computes and prints.

#[test]
fn req_007_leading_zeros_are_decimal() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    print(007);\n",
        "    print(007 + 1);\n",
        "    print(0008);\n",
        "    print(010);\n",
        "    print(00);\n",
        "}\n",
    );
    let run = run_source("req007-zeros", source);
    // `010` reads as ten, which an octal reading would make eight.
    assert_ran(&run, 0, "7\n8\n8\n10\n0\n");
}

// REQ-015: operator precedence and associativity.

#[test]
fn req_015_precedence() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    print(2 + 3 * 4);\n",
        "    print((2 + 3) * 4);\n",
        "    print(1 - 2 - 3);\n",
        "    print(2 * 3 % 4);\n",
        "    print(-2 * 3);\n",
        "    print(1 < 2 == true);\n",
        "    print(!true == false);\n",
        "    print(1 + 2 < 4 && 3 > 2);\n",
        "    print(true || false && false);\n",
        "}\n",
    );
    let run = run_source("req015", source);
    assert_ran(&run, 0, "14\n20\n-4\n2\n-6\ntrue\ntrue\ntrue\ntrue\n");
}

// REQ-016 and REQ-057: short-circuit evaluation and left-to-right order.

#[test]
fn req_016_short_circuit() {
    require_linux!();
    let source = concat!(
        "fn loud() -> Bool {\n",
        "    print(\"loud\");\n",
        "    return true;\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(false && loud());\n",
        "    print(true || loud());\n",
        "    print(true && loud());\n",
        "    print(false || loud());\n",
        "}\n",
    );
    let run = run_source("req016", source);
    assert_ran(&run, 0, "false\ntrue\nloud\ntrue\nloud\ntrue\n");
}

// REQ-016, REQ-057: the skipped right operand is not evaluated at all, so a
// trap inside it does not fire: `false && (1 / 0 == 0)` and
// `true || (1 / 0 == 0)` print a value and exit 0. Flipping the left operand
// makes the right side run and trap at the division. The Bool values are
// also compared with `!=` (REQ-021, REQ-059).

#[test]
fn req_016_short_circuit_skips_a_trapping_operand() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    print(false && (1 / 0 == 0));\n",
        "    print(true || (1 / 0 == 0));\n",
        "    print(true != false);\n",
        "    print(false != false);\n",
        "}\n",
    );
    let run = run_source("req016-short-trap", source);
    assert_ran(&run, 0, "false\ntrue\ntrue\nfalse\n");

    // The right operand is evaluated when the left does not decide.
    let source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    print(true && (1 / zero == 0));\n",
        "}\n",
    );
    let run = run_source("req016-short-trap-and", source);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at case.rf:3:22\n",
    );

    let source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    print(false || (1 / zero == 0));\n",
        "}\n",
    );
    let run = run_source("req016-short-trap-or", source);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at case.rf:3:23\n",
    );
}

// REQ-016, REQ-057: nested short-circuit operators evaluate their operands
// left to right, skip the right operand that cannot change the result, and
// keep earlier results in place across the skipped branch. trace(n) prints
// then returns n, and mark(n, b) prints then returns b.

#[test]
fn req_016_short_circuit_nested_operand_order() {
    require_linux!();
    let source = concat!(
        "fn trace(n: Int) -> Int {\n",
        "    print(n);\n",
        "    return n;\n",
        "}\n",
        "\n",
        "fn mark(n: Int, b: Bool) -> Bool {\n",
        "    print(n);\n",
        "    return b;\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(trace(1) < trace(2));\n",
        "    print(mark(1, true) && (mark(2, false) && mark(3, true)));\n",
        "    print(mark(1, false) || (mark(2, true) || mark(3, false)));\n",
        "}\n",
    );
    let run = run_source("req016-nested-order", source);
    assert_ran(&run, 0, "1\n2\ntrue\n1\n2\nfalse\n1\n2\ntrue\n");
}

// REQ-019: tail expressions are the value of a block.

#[test]
fn req_019_tail_expressions() {
    require_linux!();
    let source = concat!(
        "fn double(n: Int) -> Int {\n",
        "    n * 2\n",
        "}\n",
        "\n",
        "fn chained() -> Int {\n",
        "    double(10) + 1\n",
        "}\n",
        "\n",
        "fn say() {\n",
        "    print(\"say\")\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(double(21));\n",
        "    print(chained());\n",
        "    say();\n",
        "}\n",
    );
    let run = run_source("req019", source);
    assert_ran(&run, 0, "42\n21\nsay\n");
}

// ---------------------------------------------------------------------------
// M1 requirement coverage: language semantics, arithmetic and traps, printing.
// Every test below names the requirement it verifies in a leading comment.
// ---------------------------------------------------------------------------

// REQ-024: lexical scopes, shadowing, and the separate value and function namespaces.

#[test]
fn req_024_scopes() {
    require_linux!();

    let source = concat!(
        "fn shadow(p: Int) {\n",
        "    print(p);\n",
        "    let p: Bool = true;\n",
        "    print(p);\n",
        "}\n",
        "\n",
        "fn helper() -> Int {\n",
        "    7\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let x: Int = 1;\n",
        "    {\n",
        "        let x: Bool = true;\n",
        "        print(x);\n",
        "        let x: Int = 9;\n",
        "        print(x);\n",
        "    }\n",
        "    print(x);\n",
        "    let y: Int = helper();\n",
        "    print(y);\n",
        "    print(helper());\n",
        "    let mut z: Int = 3;\n",
        "    {\n",
        "        z = 4;\n",
        "        print(z);\n",
        "    }\n",
        "    print(z);\n",
        "    shadow(9);\n",
        "}\n",
    );
    let run = run_source("req024", source);
    assert_ran(&run, 0, "true\n9\n1\n7\n7\n4\n4\n9\ntrue\n");
}

// REQ-026: assignment to mutable locals, including through a loop.

#[test]
fn req_026_mutation() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut n: Int = 0;\n",
        "    n = 5;\n",
        "    print(n);\n",
        "    n = n + 1;\n",
        "    print(n);\n",
        "    let mut flag: Bool = false;\n",
        "    flag = !flag;\n",
        "    print(flag);\n",
        "    flag = n == 6;\n",
        "    print(flag);\n",
        "    let mut total: Int = 0;\n",
        "    let mut i: Int = 1;\n",
        "    while i <= 4 {\n",
        "        total = total + i;\n",
        "        i = i + 1;\n",
        "    }\n",
        "    print(total);\n",
        "}\n",
    );
    let run = run_source("req026", source);
    assert_ran(&run, 0, "5\n6\ntrue\ntrue\n10\n");
}

// REQ-026: assignment targets the newest visible binding, so an assignment in
// a nested block that shadows a mutable binding changes only the new one, and
// the outer binding keeps its value after the block ends. Both bindings are
// mutable and carry the same name, which is where a slot mix-up would show.

#[test]
fn req_026_assignment_through_shadowing() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    let mut a: Int = 1;\n",
        "    {\n",
        "        let mut a: Int = 100;\n",
        "        a = a + 1;\n",
        "        print(\"inner \", a);\n",
        "    }\n",
        "    print(\"outer \", a);\n",
        "    a = a * 10;\n",
        "    print(\"outer \", a);\n",
        "    let mut b: Int = 2;\n",
        "    {\n",
        "        b = b + 40;\n",
        "        print(\"shared \", b);\n",
        "    }\n",
        "    print(\"shared \", b);\n",
        "}\n",
    );
    let run = run_source("req026-shadow", source);
    assert_ran(
        &run,
        0,
        "inner 101\nouter 1\nouter 10\nshared 42\nshared 42\n",
    );
}

// REQ-027: block statements, block scopes, and block values.

#[test]
fn req_027_block_statements() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut x: Int = 1;\n",
        "    {\n",
        "        let x: Int = 2;\n",
        "        print(x);\n",
        "    }\n",
        "    print(x);\n",
        "    {\n",
        "        let y: Int = 5;\n",
        "        print(y);\n",
        "    }\n",
        "    {\n",
        "        x = x + 1;\n",
        "    }\n",
        "    print(x);\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let run = run_source("req027", source);
    assert_ran(&run, 0, "2\n1\n5\n2\ndone\n");
}

// REQ-028: if/else chains.

#[test]
fn req_028_if_chains() {
    require_linux!();

    let source = concat!(
        "fn classify(n: Int) -> Int {\n",
        "    if n < 0 {\n",
        "        return -1;\n",
        "    } else if n == 0 {\n",
        "        return 0;\n",
        "    } else {\n",
        "        return 1;\n",
        "    }\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(classify(-5));\n",
        "    print(classify(0));\n",
        "    print(classify(9));\n",
        "    let mut x: Int = 3;\n",
        "    if x == 1 {\n",
        "        print(\"one\");\n",
        "    } else if x == 2 {\n",
        "        print(\"two\");\n",
        "    } else if x == 3 {\n",
        "        print(\"three\");\n",
        "    } else {\n",
        "        print(\"other\");\n",
        "    }\n",
        "    if x == 0 {\n",
        "        print(\"no\");\n",
        "    }\n",
        "    if true {\n",
        "        if false {\n",
        "            print(\"inner-false\");\n",
        "        } else {\n",
        "            print(\"inner-else\");\n",
        "        }\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req028", source);
    assert_ran(&run, 0, "-1\n0\n1\nthree\ninner-else\n");
}

// REQ-029: while loops evaluate their condition each iteration.

#[test]
fn req_029_while() {
    require_linux!();

    let source = concat!(
        "fn tick(n: Int) -> Bool {\n",
        "    print(\"check \", n);\n",
        "    return n < 3;\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let mut i: Int = 0;\n",
        "    while tick(i) {\n",
        "        print(\"body \", i);\n",
        "        i = i + 1;\n",
        "    }\n",
        "    while false {\n",
        "        print(\"never\");\n",
        "    }\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let run = run_source("req029", source);
    assert_ran(
        &run,
        0,
        "check 0\nbody 0\ncheck 1\nbody 1\ncheck 2\nbody 2\ncheck 3\ndone\n",
    );
}

// REQ-030: loop and break.

#[test]
fn req_030_loop() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut n: Int = 0;\n",
        "    loop {\n",
        "        n = n + 1;\n",
        "        if n == 3 {\n",
        "            break;\n",
        "        }\n",
        "        print(n);\n",
        "    }\n",
        "    print(\"after \", n);\n",
        "    loop {\n",
        "        print(\"once\");\n",
        "        break;\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req030", source);
    assert_ran(&run, 0, "1\n2\nafter 3\nonce\n");
}

// REQ-031: return from functions, with and without a value.

#[test]
fn req_031_returns() {
    require_linux!();

    let source = concat!(
        "fn early(n: Int) -> Int {\n",
        "    if n > 0 {\n",
        "        return n * 2;\n",
        "    }\n",
        "    return 0;\n",
        "}\n",
        "\n",
        "fn find(target: Int) -> Int {\n",
        "    let mut i: Int = 0;\n",
        "    loop {\n",
        "        if i == target {\n",
        "            return i * 10;\n",
        "        }\n",
        "        i = i + 1;\n",
        "    }\n",
        "}\n",
        "\n",
        "fn unit_early(flag: Bool) {\n",
        "    if flag {\n",
        "        return;\n",
        "    }\n",
        "    print(\"after\");\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(early(5));\n",
        "    print(early(0));\n",
        "    print(find(3));\n",
        "    unit_early(true);\n",
        "    unit_early(false);\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let run = run_source("req031", source);
    assert_ran(&run, 0, "10\n0\n30\nafter\ndone\n");
}

// REQ-032: function declarations, parameters, and recursion.

#[test]
fn req_032_functions() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    print(add(2, 3));\n",
        "    greet(7);\n",
        "    print(factorial(6));\n",
        "    print(pick(true, 10, 20));\n",
        "    print(pick(false, 10, 20));\n",
        "}\n",
        "\n",
        "fn add(a: Int, b: Int) -> Int {\n",
        "    a + b\n",
        "}\n",
        "\n",
        "fn greet(n: Int) {\n",
        "    print(\"hello \", n);\n",
        "}\n",
        "\n",
        "fn factorial(n: Int) -> Int {\n",
        "    if n <= 1 {\n",
        "        return 1;\n",
        "    }\n",
        "    return n * factorial(n - 1);\n",
        "}\n",
        "\n",
        "fn pick(flag: Bool, yes: Int, no: Int) -> Int {\n",
        "    if flag {\n",
        "        return yes;\n",
        "    }\n",
        "    no\n",
        "}\n",
    );
    let run = run_source("req032", source);
    assert_ran(&run, 0, "5\nhello 7\n720\n10\n20\n");
}

// REQ-033: calls evaluate arguments left to right.

#[test]
fn req_033_calls() {
    require_linux!();

    let source = concat!(
        "fn trace(n: Int) -> Int {\n",
        "    print(\"arg \", n);\n",
        "    return n;\n",
        "}\n",
        "\n",
        "fn combine(a: Int, b: Int, c: Int) -> Int {\n",
        "    return a * 100 + b * 10 + c;\n",
        "}\n",
        "\n",
        "fn noop() {\n",
        "    print(\"noop\");\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(combine(trace(1), trace(2), trace(3)));\n",
        "    noop();\n",
        "    trace(9);\n",
        "    print(combine(4, combine(5, 6, 7), 8));\n",
        "}\n",
    );
    let run = run_source("req033", source);
    assert_ran(&run, 0, "arg 1\narg 2\narg 3\n123\nnoop\narg 9\n6078\n");
}

// REQ-034: a normal main exits with status zero; an empty main too.

#[test]
fn req_034_main_exit_zero() {
    require_linux!();

    let source = concat!("fn main() {\n", "    print(\"ok\");\n", "}\n",);
    let run = run_source("req034", source);
    assert_ran(&run, 0, "ok\n");

    let empty = "fn main() {}\n";
    let run = run_source("req034-empty", empty);
    assert_ran(&run, 0, "");
}

// REQ-035: break and continue in loops.

#[test]
fn req_035_break_continue() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut i: Int = 0;\n",
        "    let mut sum: Int = 0;\n",
        "    while i < 10 {\n",
        "        i = i + 1;\n",
        "        if i % 2 == 0 {\n",
        "            continue;\n",
        "        }\n",
        "        if i > 7 {\n",
        "            break;\n",
        "        }\n",
        "        sum = sum + i;\n",
        "    }\n",
        "    print(sum);\n",
        "\n",
        "    let mut n: Int = 0;\n",
        "    loop {\n",
        "        n = n + 1;\n",
        "        if n == 2 {\n",
        "            continue;\n",
        "        }\n",
        "        print(\"loop \", n);\n",
        "        if n >= 4 {\n",
        "            break;\n",
        "        }\n",
        "    }\n",
        "\n",
        "    let mut a: Int = 0;\n",
        "    while a < 2 {\n",
        "        let mut b: Int = 0;\n",
        "        while b < 3 {\n",
        "            b = b + 1;\n",
        "            if b == 2 {\n",
        "                break;\n",
        "            }\n",
        "            print(\"a=\", a, \" b=\", b);\n",
        "        }\n",
        "        a = a + 1;\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req035", source);
    assert_ran(&run, 0, "16\nloop 1\nloop 3\nloop 4\na=0 b=1\na=1 b=1\n");
}

// REQ-035: an inner `continue` targets the inner loop, not the outer one. The
// outer loop counts 1 and 2; the inner loop counts a local variable, prints
// and breaks at 2, and prints `end` after each outer iteration.

#[test]
fn req_035_inner_continue_targets_inner_loop() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    let mut outer: Int = 0;\n",
        "    while outer < 2 {\n",
        "        outer = outer + 1;\n",
        "        print(outer);\n",
        "        let mut inner: Int = 0;\n",
        "        loop {\n",
        "            inner = inner + 1;\n",
        "            if inner == 1 {\n",
        "                continue;\n",
        "            }\n",
        "            if inner == 2 {\n",
        "                print(outer, inner);\n",
        "                break;\n",
        "            }\n",
        "        }\n",
        "        print(\"end\");\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req035-continue-target", source);
    assert_ran(&run, 0, "1\n12\nend\n2\n22\nend\n");
}

// REQ-016, REQ-033, REQ-057, REQ-058: when two candidates in one expression
// would trap, the left one is evaluated first and only its trap is reported;
// a call evaluates its arguments left to right and enters the callee only
// after all arguments have been evaluated.

#[test]
fn req_057_trap_competition_and_argument_order() {
    require_linux!();

    // `(1 / 0) + (max + 1)`: only the left division is reported.
    let left = concat!(
        "fn main() {\n",
        "    print((1 / 0) + (9223372036854775807 + 1));\n",
        "}\n",
    );
    let run = run_source("req057-left-trap", left);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at case.rf:2:14\n",
    );

    // Swapping the operands reports the overflow at its own plus sign.
    let right = concat!(
        "fn main() {\n",
        "    print((9223372036854775807 + 1) + (1 / 0));\n",
        "}\n",
    );
    let run = run_source("req057-right-trap", right);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at case.rf:2:32\n",
    );

    // A call evaluates its arguments left to right. The first argument prints
    // `1`, the second traps, so the third argument and the callee body never
    // run: stdout has only `1`, and the trap points at the second argument.
    let call = concat!(
        "fn trace(n: Int) -> Int {\n",
        "    print(n);\n",
        "    return n;\n",
        "}\n",
        "fn combine(a: Int, b: Int, c: Int) -> Int {\n",
        "    print(\"body\");\n",
        "    return a + b + c;\n",
        "}\n",
        "fn main() {\n",
        "    combine(trace(1), 1 / 0, trace(3));\n",
        "}\n",
    );
    let run = run_source("req057-call-order", call);
    assert_trapped(
        &run,
        "1\n",
        "error: runtime trap: division by zero at case.rf:10:25\n",
    );
}

// REQ-027, REQ-028: a block whose value is discarded still evaluates its
// tail, so a trap in the tail of a bare block fires; and an else-if
// condition after a taken branch is never evaluated. The
// two tests use side effects that are observable only if evaluation is
// wrong.

#[test]
fn req_027_discarded_block_tail_is_evaluated() {
    require_linux!();
    // The bare block's tail is `1 / 0` (a non-unit value that is discarded):
    // evaluating it traps at the division and the print never runs.
    let source = concat!(
        "fn main() {\n",
        "    { 1 / 0 }\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let run = run_source("req027-discard-tail", source);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at case.rf:2:9\n",
    );
}

#[test]
fn req_028_skipped_else_if_condition_is_not_evaluated() {
    require_linux!();
    // The first condition is true, so the else-if condition (which would
    // trap) must not be evaluated.
    let source = concat!(
        "fn main() {\n",
        "    if true {\n",
        "        print(\"hit\");\n",
        "    } else if 1 / 0 == 0 {\n",
        "        print(\"miss\");\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req028-elseif-skip", source);
    assert_ran(&run, 0, "hit\n");

    // With the first condition false, the else-if condition is evaluated
    // and traps at the division.
    let source = concat!(
        "fn main() {\n",
        "    if false {\n",
        "        print(\"hit\");\n",
        "    } else if 1 / 0 == 0 {\n",
        "        print(\"miss\");\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req028-elseif-eval", source);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at case.rf:4:17\n",
    );
}

// REQ-056, REQ-061, REQ-064: print evaluates all of its arguments, left to
// right, before it writes any of the line, including a line longer than the
// print buffer. When a later argument traps, earlier arguments' own output
// (a nested call's print) is visible, but nothing of the outer line is: the
// long prefix, the evaluated value, and the newline are never written.

#[test]
fn req_064_failing_later_argument_writes_nothing_of_the_outer_line() {
    require_linux!();
    let long = "x".repeat(2_500);
    let source = format!(
        concat!(
            "fn step() -> Int {{\n",
            "    print(\"inner\");\n",
            "    return 7;\n",
            "}}\n",
            "fn main() {{\n",
            "    print(\"{}\", step(), 1 / 0);\n",
            "}}\n",
        ),
        long
    );
    // The division is on line 6 (the print is the second line of main) and
    // is the 2525th character of that line: "    print(" (10), the quoted
    // 2500-byte string (2502), ", step(), 1 " (13) before the "/".
    let run = run_source("req064-failing-arg", &source);
    assert_trapped(
        &run,
        "inner\n",
        "error: runtime trap: division by zero at case.rf:6:2525\n",
    );
}

// REQ-036: code after return, break, or continue is unreachable but checked.

#[test]
fn req_036_unreachable_code() {
    require_linux!();

    let source = concat!(
        "fn pick(n: Int) -> Int {\n",
        "    return n;\n",
        "    print(\"unreachable in pick\");\n",
        "}\n",
        "\n",
        "fn unit_return() {\n",
        "    return;\n",
        "    print(\"unreachable in unit\");\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(pick(7));\n",
        "    unit_return();\n",
        "    loop {\n",
        "        print(\"once\");\n",
        "        break;\n",
        "        print(\"unreachable after break\");\n",
        "    }\n",
        "    let mut i: Int = 0;\n",
        "    while i < 2 {\n",
        "        i = i + 1;\n",
        "        continue;\n",
        "        print(\"never\");\n",
        "    }\n",
        "    print(\"end\");\n",
        "}\n",
    );
    let run = run_source("req036", source);
    assert_ran(&run, 0, "7\nonce\nend\n");
}

// REQ-035, REQ-036: a nested loop's break targets the inner loop only, and a
// `continue` or a dead `break` after it still counts correctly in the flow
// analysis. The programs are accepted statically; adding a
// reachable `break;` to the outer loop makes the non-unit function fall
// through and report E1107 at the function name.

#[test]
fn req_036_nested_loop_reachability() {
    require_linux!();
    let accepted = [
        concat!(
            "fn f() -> Int {\n",
            "    loop {\n",
            "        loop {\n",
            "            break;\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn main() { }\n",
        ),
        concat!(
            "fn f() -> Int {\n",
            "    loop {\n",
            "        continue;\n",
            "        break;\n",
            "    }\n",
            "}\n",
            "fn main() { }\n",
        ),
    ];
    let dir = TempDir::new("req036-nested");
    for (index, source) in accepted.iter().enumerate() {
        let input = write_source(&dir, &format!("ok{index}.rf"), source);
        build_ok(&dir, &input, &format!("ok{index}"));
    }
    // After the inner loop completes, the outer `break;` is reachable, so the
    // outer loop can complete without a value: E1107 at `f` (line 1, column 4).
    let rejected = concat!(
        "fn f() -> Int {\n",
        "    loop {\n",
        "        loop {\n",
        "            break;\n",
        "        }\n",
        "        break;\n",
        "    }\n",
        "}\n",
        "fn main() { }\n",
    );
    let input = write_source(&dir, "bad.rf", rejected);
    let run = reef(&dir, &["build", &input, "-o", "bad"]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(
        run.err().starts_with("bad.rf:1:4: error[E1107]: "),
        "unexpected diagnostic: {}",
        run.err()
    );
    assert!(!dir.join("bad").exists());
}

// REQ-037: mutually recursive functions.

#[test]
fn req_037_mutual_recursion() {
    require_linux!();

    let source = concat!(
        "fn is_even(n: Int) -> Bool {\n",
        "    if n == 0 {\n",
        "        return true;\n",
        "    }\n",
        "    return is_odd(n - 1);\n",
        "}\n",
        "\n",
        "fn is_odd(n: Int) -> Bool {\n",
        "    if n == 0 {\n",
        "        return false;\n",
        "    }\n",
        "    return is_even(n - 1);\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(is_even(10));\n",
        "    print(is_odd(10));\n",
        "    print(is_even(7));\n",
        "    print(is_odd(7));\n",
        "}\n",
    );
    let run = run_source("req037", source);
    assert_ran(&run, 0, "true\nfalse\nfalse\ntrue\n");
}

// REQ-050: the extremes of Int print as decimal text.

#[test]
fn req_050_int_representation() {
    require_linux!();
    let run = build_and_run_fixture("int_bounds.rf");
    assert_ran(
        &run,
        0,
        "9223372036854775807\n-9223372036854775808\ntrue\ntrue\ntrue\n",
    );
}

// REQ-051: checked arithmetic traps on overflow for addition, subtraction,
// and multiplication.

#[test]
fn req_051_checked_arithmetic() {
    require_linux!();

    let add = concat!(
        "fn main() {\n",
        "    print(9223372036854775807 + 1);\n",
        "}\n",
    );
    let run = run_source("req051-add", add);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at case.rf:2:31\n",
    );

    let sub = concat!(
        "fn main() {\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    print(min - 1);\n",
        "}\n",
    );
    let run = run_source("req051-sub", sub);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at case.rf:3:15\n",
    );

    let mul = concat!(
        "fn main() {\n",
        "    print(9223372036854775807 * 2);\n",
        "}\n",
    );
    let run = run_source("req051-mul", mul);
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at case.rf:2:31\n",
    );
}

// REQ-051, REQ-053: every overflow direction traps at the operator that
// overflows, with a visible prefix from the preceding print, and the
// boundary values that do not overflow print normally.

#[test]
fn req_051_overflow_directions() {
    require_linux!();

    // `min + (-1)` traps at the binary plus, not at the unary minus.
    let min_plus_neg = concat!(
        "fn main() {\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    print(\"before\");\n",
        "    print(min + (-1));\n",
        "}\n",
    );
    let run = run_source("req051-min-plus-neg", min_plus_neg);
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: integer overflow at case.rf:4:15\n",
    );

    // `max - (-1)` traps at the binary minus.
    let max_sub_neg = concat!(
        "fn main() {\n",
        "    let max: Int = 9223372036854775807;\n",
        "    print(\"before\");\n",
        "    print(max - (-1));\n",
        "}\n",
    );
    let run = run_source("req051-max-sub-neg", max_sub_neg);
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: integer overflow at case.rf:4:15\n",
    );

    // `min * (-1)` overflows positively and `min * 2` negatively; both point
    // at the multiplication sign.
    for (name, expression) in [
        ("req051-min-mul-neg", "min * (-1)"),
        ("req051-min-mul-two", "min * 2"),
    ] {
        let source = format!(
            "fn main() {{\n    let min: Int = -9223372036854775807 - 1;\n    print(\"before\");\n    print({expression});\n}}\n"
        );
        let run = run_source(name, &source);
        assert_trapped(
            &run,
            "before\n",
            "error: runtime trap: integer overflow at case.rf:4:15\n",
        );
    }

    // The products that stay in range print the exact values.
    let boundary = concat!(
        "fn main() {\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    let max: Int = 9223372036854775807;\n",
        "    print(min * 1);\n",
        "    print(min * 0);\n",
        "    print(min + 0);\n",
        "    print(max - 0);\n",
        "}\n",
    );
    let run = run_source("req051-boundary", boundary);
    assert_ran(
        &run,
        0,
        "-9223372036854775808\n0\n-9223372036854775808\n9223372036854775807\n",
    );
}

// REQ-052: unary negation traps at Int::MIN and works elsewhere.

#[test]
fn req_052_unary_negation_traps_at_min() {
    require_linux!();
    let run = build_and_run_fixture("overflow_neg.rf");
    assert_trapped(
        &run,
        "-9223372036854775808\n",
        "error: runtime trap: integer overflow at overflow_neg.rf:5:18\n",
    );

    let source = concat!(
        "fn main() {\n",
        "    print(-9223372036854775807);\n",
        "    let x: Int = 5;\n",
        "    print(-x);\n",
        "    print(-(2 + 3));\n",
        "}\n",
    );
    let run = run_source("req052-ok", source);
    assert_ran(&run, 0, "-9223372036854775807\n-5\n-5\n");
}

// REQ-053: addition, subtraction, and multiplication.

#[test]
fn req_053_add_sub_mul() {
    require_linux!();
    let run = build_and_run_fixture("arith.rf");
    assert_ran(&run, 0, "5\n-3\n42\n3\n-3\n-3\n3\n1\n-1\n1\n-1\n");

    let source = concat!(
        "fn main() {\n",
        "    print(2 + 3);\n",
        "    print(7 - 10);\n",
        "    print(6 * 7);\n",
        "    print(9223372036854775807 - 1);\n",
        "    print(-9223372036854775807 - 1);\n",
        "    print(3037000499 * 3037000499);\n",
        "    print(1000000000 * 1000000000);\n",
        "    print(0 - 5);\n",
        "    print(9223372036854775807 + 0);\n",
        "}\n",
    );
    let run = run_source("req053", source);
    assert_ran(
        &run,
        0,
        "5\n-3\n42\n9223372036854775806\n-9223372036854775808\n9223372030926249001\n1000000000000000000\n-5\n9223372036854775807\n",
    );
}

// REQ-054: division truncates towards zero; division by zero and Int::MIN /
// -1 trap.

#[test]
fn req_054_division_truncates_towards_zero() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    print(7 / 2);\n",
        "    print(-7 / 2);\n",
        "    print(7 / -2);\n",
        "    print(-7 / -2);\n",
        "    print(0 / 5);\n",
        "    print(1 / 1);\n",
        "}\n",
    );
    let run = run_source("req054", source);
    assert_ran(&run, 0, "3\n-3\n-3\n3\n0\n1\n");
    let run = build_and_run_fixture("div_zero.rf");
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: division by zero at div_zero.rf:5:13\n",
    );
    let run = build_and_run_fixture("overflow_div.rf");
    assert_trapped(
        &run,
        "-9223372036854775808\n",
        "error: runtime trap: integer overflow at overflow_div.rf:5:15\n",
    );
}

// REQ-054, REQ-055: every division and remainder other than `Int::MIN / -1`
// and `Int::MIN % -1` succeeds, including the extreme dividends.

#[test]
fn req_054_division_near_the_extremes_succeeds() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    let max: Int = 9223372036854775807;\n",
        "    print(min / 1);\n",
        "    print(min / 2);\n",
        "    print(min / -2);\n",
        "    print(min % 2);\n",
        "    print(min % -2);\n",
        "    print(max / 1);\n",
        "    print(max / -1);\n",
        "    print(max % -1);\n",
        "    print(max / 2);\n",
        "    print(0 / -1);\n",
        "    print(0 % -1);\n",
        "}\n",
    );
    let run = run_source("req054-extremes", source);
    assert_ran(
        &run,
        0,
        concat!(
            "-9223372036854775808\n",
            "-4611686018427387904\n",
            "4611686018427387904\n",
            "0\n",
            "0\n",
            "9223372036854775807\n",
            "-9223372036854775807\n",
            "0\n",
            "4611686018427387903\n",
            "0\n",
            "0\n",
        ),
    );
}

// REQ-054, REQ-055: Int::MIN is a valid divisor. Only `Int::MIN / -1` and
// `Int::MIN % -1` trap; every operation whose divisor is Int::MIN succeeds,
// including `Int::MAX / Int::MIN`, `Int::MAX % Int::MIN`, `Int::MIN /
// Int::MIN`, `Int::MIN % Int::MIN`, and `-1 % Int::MIN`.

#[test]
fn req_054_min_as_divisor_succeeds() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    let max: Int = 9223372036854775807;\n",
        "    print(max / min);\n",
        "    print(max % min);\n",
        "    print(min / min);\n",
        "    print(min % min);\n",
        "    print(-1 % min);\n",
        "}\n",
    );
    let run = run_source("req054-min-divisor", source);
    assert_ran(
        &run,
        0,
        concat!("0\n", "9223372036854775807\n", "1\n", "0\n", "-1\n",),
    );
}

// REQ-055: the remainder takes the sign of the dividend; remainder by zero
// and Int::MIN % -1 trap.

#[test]
fn req_055_remainder_sign() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    print(7 % 2);\n",
        "    print(-7 % 2);\n",
        "    print(7 % -2);\n",
        "    print(-7 % -2);\n",
        "    print(0 % 3);\n",
        "}\n",
    );
    let run = run_source("req055", source);
    assert_ran(&run, 0, "1\n-1\n1\n-1\n0\n");
    let run = build_and_run_fixture("rem_zero.rf");
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at rem_zero.rf:4:13\n",
    );
    let run = build_and_run_fixture("overflow_rem.rf");
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at overflow_rem.rf:4:15\n",
    );
}

// REQ-056: runtime trap diagnostics: exact text, exit status 70, output kept.

#[test]
fn req_056_trap_diagnostic() {
    require_linux!();
    let run = build_and_run_fixture("overflow_neg.rf");
    assert_trapped(
        &run,
        "-9223372036854775808\n",
        "error: runtime trap: integer overflow at overflow_neg.rf:5:18\n",
    );
    let run = build_and_run_fixture("overflow_div.rf");
    assert_trapped(
        &run,
        "-9223372036854775808\n",
        "error: runtime trap: integer overflow at overflow_div.rf:5:15\n",
    );
    let run = build_and_run_fixture("div_zero.rf");
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: division by zero at div_zero.rf:5:13\n",
    );
    let run = build_and_run_fixture("rem_zero.rf");
    assert_trapped(
        &run,
        "",
        "error: runtime trap: division by zero at rem_zero.rf:4:13\n",
    );
    let run = build_and_run_fixture("overflow_rem.rf");
    assert_trapped(
        &run,
        "",
        "error: runtime trap: integer overflow at overflow_rem.rf:4:15\n",
    );
}

// REQ-057: evaluation order is left to right and depth first.

#[test]
fn req_057_evaluation_order() {
    require_linux!();
    let run = build_and_run_fixture("order.rf");
    assert_ran(&run, 0, "one\ntwo\nthree\n7\n");

    let source = concat!(
        "fn step(n: Int) -> Int {\n",
        "    print(n);\n",
        "    return n;\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let x: Int = step(1) + step(2) * step(3);\n",
        "    print(x);\n",
        "    print(step(4), step(5));\n",
        "}\n",
    );
    let run = run_source("req057-step", source);
    assert_ran(&run, 0, "1\n2\n3\n7\n4\n5\n45\n");
}

// REQ-058: a trap is unrecoverable: no later statement runs.

#[test]
fn req_058_traps_are_unrecoverable() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut x: Int = 1;\n",
        "    print(\"first\");\n",
        "    x = 1 / 0;\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let run = run_source("req058", source);
    assert_trapped(
        &run,
        "first\n",
        "error: runtime trap: division by zero at case.rf:4:11\n",
    );

    let boom = concat!(
        "fn boom(n: Int) -> Int {\n",
        "    return 100 / n;\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(\"before\");\n",
        "    let mut i: Int = 0;\n",
        "    while i < 3 {\n",
        "        print(boom(i));\n",
        "        i = i + 1;\n",
        "    }\n",
        "    print(\"after\");\n",
        "}\n",
    );
    let run = run_source("req058-boom", boom);
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: division by zero at case.rf:2:16\n",
    );
}

// REQ-059: comparisons never trap.

#[test]
fn req_059_comparisons_never_trap() {
    require_linux!();
    let run = build_and_run_fixture("bools.rf");
    assert_ran(
        &run,
        0,
        "true\nfalse\ntrue\ntrue\ntrue\nfalse\ntrue\ntrue\nfalse\nfalse\ntrue\ntrue\n",
    );
    let run = build_and_run_fixture("int_bounds.rf");
    assert_ran(
        &run,
        0,
        "9223372036854775807\n-9223372036854775808\ntrue\ntrue\ntrue\n",
    );

    let source = concat!(
        "fn main() {\n",
        "    let max: Int = 9223372036854775807;\n",
        "    let min: Int = -9223372036854775807 - 1;\n",
        "    print(min < max);\n",
        "    print(min == min);\n",
        "    print(max != min);\n",
        "    print(min <= max);\n",
        "    print(max >= min);\n",
        "    print(min > max);\n",
        "}\n",
    );
    let run = run_source("req059", source);
    assert_ran(&run, 0, "true\ntrue\ntrue\ntrue\ntrue\nfalse\n");
}

// REQ-060: print arguments: string literals, Int, Bool, and no arguments.
// REQ-014: a parenthesised group is transparent to the block-tail position,
// so a parenthesised `print` tail is valid where a bare `print` tail is.

#[test]
fn req_060_print_arguments() {
    require_linux!();

    let source = concat!(
        "fn say() {\n",
        "    print(\"tail\")\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let n: Int = 40;\n",
        "    let b: Bool = true;\n",
        "    print(\"n=\", n + 2, \" b=\", b);\n",
        "    print();\n",
        "    print(n);\n",
        "    print(b);\n",
        "    say();\n",
        "    print(\"sum=\", 1 + 2, \" ok=\", 3 < 4);\n",
        "}\n",
    );
    let run = run_source("req060", source);
    assert_ran(&run, 0, "n=42 b=true\n\n40\ntrue\ntail\nsum=3 ok=true\n");
}

// REQ-061: decimal formatting at the digit-count boundaries and at the two
// extreme values, including the shortest and longest forms. Adjacent `Int`
// arguments are concatenated without a separator, so the two 18/19-digit
// values on one line must run together.

#[test]
fn req_061_decimal_digit_boundaries() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    print(0);\n",
        "    print(\"9=\", 9, \" 10=\", 10, \" 99=\", 99, \" 100=\", 100);\n",
        "    print(\"-9=\", -9, \" -10=\", -10, \" -99=\", -99, \" -100=\", -100);\n",
        "    print(999999999999999999, 1000000000000000000);\n",
        "    print(9223372036854775807);\n",
        "    print(-9223372036854775807 - 1);\n",
        "}\n",
    );
    let run = run_source("req061-digits", source);
    assert_ran(
        &run,
        0,
        concat!(
            "0\n",
            "9=9 10=10 99=99 100=100\n",
            "-9=-9 -10=-10 -99=-99 -100=-100\n",
            "9999999999999999991000000000000000000\n",
            "9223372036854775807\n",
            "-9223372036854775808\n",
        ),
    );
}

// REQ-061: print formatting for every printable form.

#[test]
fn req_061_print_formatting() {
    require_linux!();
    let run = build_and_run_fixture("print_cases.rf");
    assert_ran(
        &run,
        0,
        "text\nabc\n0\n-1\n1234567890123456789\ntrue\nfalse\nn=42 ok=true\n\n",
    );

    let source = concat!(
        "fn main() {\n",
        "    print(0);\n",
        "    print(10);\n",
        "    print(-100);\n",
        "    print(-9223372036854775807 - 1);\n",
        "    print(9223372036854775807);\n",
        "    print(true, false);\n",
        "    print(\"\");\n",
        "    print(\"a\", 1, true);\n",
        "}\n",
    );
    let run = run_source("req061", source);
    assert_ran(
        &run,
        0,
        "0\n10\n-100\n-9223372036854775808\n9223372036854775807\ntruefalse\n\na1true\n",
    );
}

// REQ-062: print writes string bytes exactly: tabs, newlines, CR, backslash,
// quote, NUL, and multi-byte UTF-8.

#[test]
fn req_062_print_bytes() {
    require_linux!();
    let run = build_and_run_fixture("print_bytes.rf");
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.stderr, b"");
    assert_eq!(
        run.stdout,
        b"a\tb\nline\nbreak\ncr\rhere\nback\\slash\nquote\"end\nnul\0byte\n\xe4\xb8\xad\xe6\x96\x87 \xc3\xa9\n".to_vec()
    );
}

// REQ-063: a successful program writes nothing but its print output.

#[test]
fn req_063_program_output_streams() {
    require_linux!();

    let source = concat!(
        "fn main() {\n",
        "    let mut i: Int = 0;\n",
        "    while i < 3 {\n",
        "        i = i + 1;\n",
        "    }\n",
        "}\n",
    );
    let run = run_source("req063", source);
    assert_ran(&run, 0, "");
    let run = build_and_run_fixture("hello.rf");
    assert_ran(&run, 0, "hello\n");
}

// REQ-064: output written before a trap is visible.

#[test]
fn req_064_output_before_trap() {
    require_linux!();
    let run = build_and_run_fixture("div_zero.rf");
    assert_trapped(
        &run,
        "before\n",
        "error: runtime trap: division by zero at div_zero.rf:5:13\n",
    );

    let source = concat!(
        "fn main() {\n",
        "    print(\"one\");\n",
        "    print(\"two\");\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let run = run_source("req064", source);
    assert_trapped(
        &run,
        "one\ntwo\n",
        "error: runtime trap: division by zero at case.rf:5:13\n",
    );
}

// REQ-084: a built program runs without reef on PATH or in the environment.

#[test]
fn req_084_built_program_runs_without_reef() {
    require_linux!();
    let dir = TempDir::new("req084");
    let input = copy_fixture(&dir, "hello.rf");
    build_ok(&dir, &input, "prog");
    let bare = TempDir::new("req084-bare");
    fs::copy(dir.join("prog"), bare.join("hello-copy")).expect("copy the built program");
    let output = run_program_without_environment(&bare.join("hello-copy"));
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"hello\n");
    assert!(output.stderr.is_empty());
}

// REQ-083: the produced program is a native executable that needs neither the
// reef binary nor the source file at run time.

#[test]
fn req_083_program_runs_after_the_source_is_gone() {
    require_linux!();
    let dir = TempDir::new("req083");
    let input = copy_fixture(&dir, "hello.rf");
    build_ok(&dir, &input, "prog");
    // Remove the source and move the program to a directory it has never been
    // built in, then run it with an empty environment.
    fs::remove_file(dir.join(&input)).expect("remove the source file");
    assert!(!dir.join(&input).exists());
    let elsewhere = TempDir::new("req083-elsewhere");
    fs::copy(dir.join("prog"), elsewhere.join("standalone")).expect("copy the built program");
    fs::remove_file(dir.join("prog")).expect("remove the original program");
    let output = run_program_without_environment(&elsewhere.join("standalone"));
    assert_eq!(output.status.code(), Some(0), "the program did not run");
    assert_eq!(output.stdout, b"hello\n");
    assert!(output.stderr.is_empty());
}

// REQ-061: print evaluates its arguments left to right before any output of
// the line is written, even when the line is streamed in chunks.

#[test]
fn req_061_print_argument_order_with_long_line() {
    require_linux!();
    let text = "x".repeat(1100);
    let source = format!(
        "fn probe() -> Int {{\n    print(\"inner\");\n    7\n}}\n\nfn main() {{\n    print(\"{text}\", probe());\n}}\n"
    );
    let run = run_source("req061-order", &source);
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.out(), format!("inner\n{text}7\n"));
    assert_eq!(run.err(), "");
}

// REQ-062 and REQ-064: the fixed-size buffer boundary is exact. A line whose
// bytes fit the buffer is written in one piece, and a line one byte longer is
// streamed without losing or reordering anything.

#[test]
fn req_062_buffer_boundary_is_exact() {
    require_linux!();
    // The buffer is sized to the widest line and capped at 1 KiB. With the
    // line feed included the printed line is one byte longer than the
    // literal: 1,023 and 1,024 bytes fit (the widest line and the cap), and
    // 1,025 is the first length whose line does not fit the capped buffer
    // and is streamed. 2,047 and 2,048 continue the same boundary at twice
    // the cap.
    for length in [1_022usize, 1_023, 1_024, 2_046, 2_047, 2_048] {
        let text = "x".repeat(length);
        let source = format!("fn main() {{\n    print(\"{text}\");\n}}\n");
        let run = run_source("req062-boundary", &source);
        assert_eq!(run.status, 0, "length {length}: {}", run.err());
        assert_eq!(run.out(), format!("{text}\n"), "length {length}");
        assert_eq!(run.err(), "", "length {length}");
    }
}

// REQ-062: a large print literal is streamed through a fixed-size buffer.
// REQ-036 not involved: this is about stack depth, not control flow.

#[test]
fn req_062_large_print_literal() {
    require_linux!();
    let text = "x".repeat(16_000);
    let source = format!(
        "fn down(n: Int) -> Int {{\n    if n == 0 {{\n        print(\"{text}\");\n        return 0;\n    }}\n    return down(n - 1);\n}}\n\nfn main() {{\n    down(600);\n}}\n"
    );
    let run = run_source("req062-large", &source);
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.out(), format!("{text}\n"));
    assert_eq!(run.err(), "");
}

// REQ-062: all print sites in a function share one print buffer, so many
// print statements in a recursive function do not multiply the stack frame.

#[test]
fn req_062_shared_print_buffer_recursion() {
    require_linux!();
    let mut sites = String::new();
    for _ in 0..40 {
        sites.push_str("    if n == 999 { print(\"unused\"); }\n");
    }
    let source = format!(
        "fn down(n: Int) -> Int {{\n    if n == 0 {{\n        print(\"done\");\n        return 0;\n    }}\n{sites}    return down(n - 1);\n}}\n\nfn main() {{\n    print(down(500));\n}}\n"
    );
    let run = run_source("req062-shared", &source);
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.out(), "done\n0\n");
    assert_eq!(run.err(), "");
}

// REQ-061: every print_int site in a function shares one 24-byte digit
// scratch slot, so many integer print sites in a recursive function do not
// multiply the stack frame.

#[test]
fn req_061_shared_int_scratch_recursion() {
    require_linux!();
    let mut sites = String::new();
    for _ in 0..40 {
        sites.push_str("    if n == 999 { print(n); }\n");
    }
    let source = format!(
        "fn down(n: Int) -> Int {{\n    if n == 0 {{\n        print(\"done\");\n        return 0;\n    }}\n{sites}    return down(n - 1);\n}}\n\nfn main() {{\n    print(down(500));\n}}\n"
    );
    let run = run_source("req061-int-scratch", &source);
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.out(), "done\n0\n");
    assert_eq!(run.err(), "");
}

// REQ-056: trap sites share the print buffer too, so many trap sites in a
// recursive function do not add a message buffer to each frame.

#[test]
fn req_056_shared_trap_message_buffer_recursion() {
    require_linux!();
    let mut sites = String::new();
    for _ in 0..40 {
        sites.push_str("    if n == 999 { print(1 / 0); }\n");
    }
    let source = format!(
        "fn down(n: Int) -> Int {{\n    if n == 0 {{\n        print(\"done\");\n        return 0;\n    }}\n{sites}    return down(n - 1);\n}}\n\nfn main() {{\n    print(down(500));\n}}\n"
    );
    let run = run_source("req056-shared", &source);
    assert_eq!(run.status, 0, "stderr:\n{}", run.err());
    assert_eq!(run.out(), "done\n0\n");
    assert_eq!(run.err(), "");
}

// REQ-016: nested short-circuit expressions must keep their own results.

#[test]
fn req_016_nested_short_circuit() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    print(!(true && true) && true);\n",
        "    print(!(false || false) || false);\n",
        "    print(true && (true || false));\n",
        "    print(false || (true && true));\n",
        "}\n",
    );
    let run = run_source("req016-nested", source);
    assert_ran(&run, 0, "false\ntrue\ntrue\ntrue\n");
}

// REQ-024: a name followed by a call denotes the declared function, even when
// a variable of that name is in scope.

#[test]
fn req_024_function_call_wins_over_variable() {
    require_linux!();
    let source = concat!(
        "fn twice(n: Int) -> Int {\n",
        "    n * 2\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let twice: Int = 5;\n",
        "    print(twice);\n",
        "    print(twice(21));\n",
        "}\n",
    );
    let run = run_source("req024-call-namespace", source);
    assert_ran(&run, 0, "5\n42\n");
}

// REQ-023, REQ-024: a shadowing binding is not visible in its own
// initializer; `let x = x + 1;` after an outer x reads the old binding and
// binds a new one, so the second print shows the old value plus one.

#[test]
fn req_023_let_initializer_sees_the_outer_binding() {
    require_linux!();
    let source = concat!(
        "fn main() {\n",
        "    let x = 1;\n",
        "    let x = x + 1;\n",
        "    print(x);\n",
        "    {\n",
        "        let x = x + 10;\n",
        "        print(x);\n",
        "    }\n",
        "    print(x);\n",
        "}\n",
    );
    let run = run_source("req023-let-init-visibility", source);
    assert_ran(&run, 0, "2\n12\n2\n");
}

// REQ-023: a single-assignment binding is a direct SSA value, and bindings in
// nested blocks, branches, and loops still read the right definition.

#[test]
fn req_023_single_assignment_bindings_across_control_flow() {
    require_linux!();
    let source = concat!(
        "fn pick(n: Int) -> Int {\n",
        "    if n == 0 {\n",
        "        let zero = 10;\n",
        "        return zero;\n",
        "    } else {\n",
        "        let other = n * 2;\n",
        "        return other + 1;\n",
        "    }\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let base = pick(4);\n",
        "    print(base);\n",
        "    let mut total = 0;\n",
        "    let mut i = 0;\n",
        "    while i < 3 {\n",
        "        let doubled = i * 2;\n",
        "        total = total + doubled;\n",
        "        i = i + 1;\n",
        "    }\n",
        "    print(total);\n",
        "    {\n",
        "        let inner = total + 1;\n",
        "        print(inner);\n",
        "    }\n",
        "    print(base + total);\n",
        "}\n",
    );
    let run = run_source("req023-single-assignment", source);
    assert_ran(&run, 0, "9\n6\n7\n15\n");
}

// REQ-023: many sequential single-assignment bindings each last until their
// block ends; code generation must not depend on overlapping variable slots.

#[test]
fn req_023_many_single_assignment_bindings() {
    require_linux!();
    let mut body = String::new();
    for index in 0..200 {
        body.push_str(&format!("    if true {{\n        let x{index} = {index};\n        if x{index} != {index} {{ print(\"bad\"); }}\n    }}\n"));
    }
    let source = format!("fn main() {{\n{body}    print(\"ok\");\n}}\n");
    let run = run_source("req023-many-bindings", &source);
    assert_ran(&run, 0, "ok\n");
}

// REQ-014, REQ-060: a parenthesised group is transparent to the block-tail
// position. A group around `print` is valid where a bare `print` tail is,
// and it still writes the line.

#[test]
fn req_060_parenthesised_print_tail() {
    require_linux!();
    let source = concat!(
        "fn say() {\n",
        "    (print(\"tail\"))\n",
        "}\n",
        "\n",
        "fn deep() {\n",
        "    ((print(\"nested\")))\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    say();\n",
        "    deep();\n",
        "    if true { (print(\"branch\")) }\n",
        "}\n",
    );
    let run = run_source("req060-paren-tail", source);
    assert_ran(&run, 0, "tail\nnested\nbranch\n");
}

// REQ-064: a write that cannot make progress ends the write attempt and the
// program continues. A write to a full device (ENOSPC) is such a failure:
// the program must not trap, abort, or report a diagnostic.

#[cfg(target_os = "linux")]
#[test]
fn req_064_write_failure_ends_the_attempt_and_the_program_continues() {
    require_linux!();
    let dir = TempDir::new("req064-full");
    let source = concat!(
        "fn main() {\n",
        "    print(\"before\");\n",
        "    print(\"after\");\n",
        "}\n",
    );
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let full = fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full");
    let output = std::process::Command::new(dir.join("prog"))
        .stdout(full)
        .output()
        .expect("run program");
    assert_eq!(
        output.status.code(),
        Some(0),
        "a failed write must not change the exit status"
    );
    assert!(
        output.stderr.is_empty(),
        "a failed write must not write a diagnostic"
    );

    // A trap after the failed print proves that execution continued: the
    // program is not killed or stopped by the failed write.
    let trap_source = concat!(
        "fn main() {\n",
        "    print(\"before\");\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let trap_input = write_source(&dir, "trap.rf", trap_source);
    build_ok(&dir, &trap_input, "trapprog");
    let full = fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full");
    let output = std::process::Command::new(dir.join("trapprog"))
        .stdout(full)
        .output()
        .expect("run trapprog");
    assert_eq!(
        output.status.code(),
        Some(70),
        "a trap after a failed write must still trap"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at trap.rf:4:13\n"
    );
}

// REQ-064: a short write is retried. A preloaded write() returns EINTR once,
// then accepts one byte at a time, so the runtime's retry loop must
// reassemble the complete line. The shim logs both injections so the test
// cannot pass without them.

#[cfg(target_os = "linux")]
#[test]
fn req_064_short_write_and_eintr_are_retried() {
    require_linux!();
    let dir = TempDir::new("req064-short-write");
    let source = "fn main() {\n    print(\"abcdefghij\");\n}\n";
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");

    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <errno.h>\n",
            "#include <fcntl.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static int interrupted = 0;\n",
            "static int shorted = 0;\n",
            "static void note(const char *what) {\n",
            "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "    if (!path) return;\n",
            "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
            "    if (fd >= 0) { real_write(fd, what, strlen(what)); close(fd); }\n",
            "}\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 1 && !interrupted) { interrupted = 1; note(\"eintr\\n\"); errno = EINTR; return -1; }\n",
            "    if (fd == 1 && count > 1) { shorted += 1; note(\"short\\n\"); return real_write(fd, buf, 1); }\n",
            "    return real_write(fd, buf, count);\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "abcdefghij\n");
    assert!(output.stderr.is_empty());
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    assert!(
        log.contains("eintr"),
        "the shim did not inject EINTR: {log:?}"
    );
    let shorts = log.matches("short").count();
    assert!(
        shorts >= 2,
        "the shim did not force repeated short writes ({shorts}): {log:?}"
    );
}

/// Builds `source` into `{tag}/prog` with the write shim source `shim`,
/// runs it with `LD_PRELOAD`, and returns the run and the shim log.
#[cfg(target_os = "linux")]
fn run_with_write_shim(tag: &str, source: &str, shim: &str) -> (Run, String) {
    let dir = TempDir::new(tag);
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let shim_c = dir.join("shim.c");
    fs::write(&shim_c, shim).expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim_c)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    let run = Run {
        stdout: output.stdout,
        stderr: output.stderr,
        status: output.status.code().unwrap_or(-1),
    };
    let log = fs::read_to_string(dir.join("shim.log")).unwrap_or_default();
    (run, log)
}

// REQ-064: a short write whose remaining bytes then fail (zero bytes) keeps
// the three accepted bytes of that line, and the next `print` still writes
// The shim accepts the first three bytes of the first write,
// then fails twice without progress.

#[cfg(target_os = "linux")]
#[test]
fn req_064_short_write_then_failure_keeps_its_prefix() {
    require_linux!();
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <errno.h>\n",
        "#include <fcntl.h>\n",
        "#include <stdlib.h>\n",
        "#include <string.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static int stage = 0;\n",
        "static void note(const char *what) {\n",
        "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
        "    if (!path) return;\n",
        "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
        "    if (fd >= 0) { real_write(fd, what, strlen(what)); close(fd); }\n",
        "}\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 1) {\n",
        "        if (stage == 0) {\n",
        "            stage = 1;\n",
        "            note(\"partial 3\\n\");\n",
        "            errno = 0;\n",
        "            return real_write(fd, buf, 3);\n",
        "        }\n",
        "        if (stage == 1) { stage = 2; note(\"fail-again\\n\"); errno = EIO; return -1; }\n",
        "    }\n",
        "    return real_write(fd, buf, count);\n",
        "}\n",
    );
    let (run, log) = run_with_write_shim(
        "req064-short-then-fail",
        "fn main() {\n    print(\"abcdefghij\");\n    print(\"next\");\n}\n",
        shim,
    );
    // The first line keeps the three bytes the shim accepted; the rest of
    // the failed chunk is dropped, and the next print is still written.
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "abcnext\n");
    assert!(run.err().is_empty());
    assert!(
        log.contains("partial 3"),
        "the shim did not short-write: {log:?}"
    );
    assert!(log.contains("fail-again"), "the shim did not fail: {log:?}");
}

// REQ-064: a trap whose message write cannot progress after a partial write
// leaves the accepted prefix on standard error and still exits 70
// The message is `error: runtime trap: division by zero at
// ...`; the shim accepts its first three bytes and then fails.

#[cfg(target_os = "linux")]
#[test]
fn req_064_short_write_then_failure_in_a_trap_keeps_the_prefix() {
    require_linux!();
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <errno.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static int stage = 0;\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 2) {\n",
        "        if (stage == 0) { stage = 1; return real_write(fd, buf, 3); }\n",
        "        if (stage == 1) { stage = 2; errno = EIO; return -1; }\n",
        "    }\n",
        "    return real_write(fd, buf, count);\n",
        "}\n",
    );
    let (run, _log) = run_with_write_shim(
        "req064-trap-short-fail",
        "fn main() {\n    let zero: Int = 0;\n    print(1 / zero);\n}\n",
        shim,
    );
    assert_eq!(run.status, 70, "stderr: {:?}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(
        run.err(),
        "err",
        "only the accepted prefix of the trap line may remain: {:?}",
        run.err()
    );
}

// REQ-064: a write that returns EAGAIN waits for the descriptor with poll;
// when poll is interrupted it is retried, and the line is written completely
// with no repeated prefix. The shim logs the order of the
// events and the poll arguments it observed.

#[cfg(target_os = "linux")]
#[test]
fn req_064_poll_interrupted_is_retried() {
    require_linux!();
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <errno.h>\n",
        "#include <fcntl.h>\n",
        "#include <poll.h>\n",
        "#include <stdlib.h>\n",
        "#include <stdio.h>\n",
        "#include <string.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static int (*real_poll)(struct pollfd *, nfds_t, int) = 0;\n",
        "static int polls = 0;\n",
        "static FILE *log_file(void) {\n",
        "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
        "    if (!path) return 0;\n",
        "    return fopen(path, \"a\");\n",
        "}\n",
        "static void note(const char *what) {\n",
        "    FILE *f = log_file();\n",
        "    if (!f) return;\n",
        "    fprintf(f, \"%s\\n\", what);\n",
        "    fclose(f);\n",
        "}\n",
        "int poll(struct pollfd *fds, nfds_t n, int timeout) {\n",
        "    if (!real_poll) real_poll = (int (*)(struct pollfd *, nfds_t, int))dlsym(RTLD_NEXT, \"poll\");\n",
        "    polls += 1;\n",
        "    char line[128];\n",
        "    snprintf(line, sizeof(line), \"poll %d fd=%d events=%d n=%lu\", polls, fds[0].fd, (int)fds[0].events, (unsigned long)n);\n",
        "    note(line);\n",
        "    if (polls == 1) { errno = EINTR; return -1; }\n",
        "    return real_poll(fds, n, timeout);\n",
        "}\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 1 && polls == 0) { note(\"eagain\"); errno = EAGAIN; return -1; }\n",
        "    ssize_t done = real_write(fd, buf, count);\n",
        "    note(\"write\");\n",
        "    return done;\n",
        "}\n",
    );
    let (run, log) = run_with_write_shim(
        "req064-poll-eintr",
        "fn main() {\n    print(\"complete line\");\n}\n",
        shim,
    );
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "complete line\n", "log: {log:?}");
    assert!(run.err().is_empty());
    let order: Vec<&str> = log
        .lines()
        .filter(|line| !line.starts_with("poll "))
        .collect();
    assert_eq!(order, vec!["eagain", "write"], "log: {log:?}");
    let polls: Vec<&str> = log
        .lines()
        .filter(|line| line.starts_with("poll "))
        .collect();
    assert_eq!(polls.len(), 2, "poll must be retried after EINTR: {log:?}");
    for line in &polls {
        assert!(
            line.contains("fd=1") && line.contains("events=4") && line.contains("n=1"),
            "unexpected poll arguments: {line:?}"
        );
    }
}

/// Returns `len` bytes that cycle through the alphabet from `start`, so the
/// chunks of a long printed line and the bytes kept from a partially written
/// chunk are distinguishable in the output.
#[cfg(target_os = "linux")]
fn cycling_letters(start: u8, len: usize) -> String {
    // Wrap inside the alphabet of `start`, so the bytes stay letters: a bare
    // `start + index % 26` would pass beyond `Z` or `z` into characters such
    // as the backslash and the quote, which a Reef string literal cannot hold.
    let base = if start.is_ascii_uppercase() {
        b'A'
    } else {
        b'a'
    };
    (0..len)
        .map(|index| (base + (start - base + (index % 26) as u8) % 26) as char)
        .collect()
}

// REQ-064: a short write in the middle chunk of a long line whose remaining
// bytes then fail keeps the accepted prefix, drops the rest of that chunk,
// and still writes later chunks of the same line, the newline, and the next
// print. The shim accepts three bytes of the second 1 KiB chunk
// and then fails every write until the third chunk begins; the shim log pins
// the exact requests and verifies that the retry buffer starts at the fourth
// byte of the middle chunk.

#[cfg(target_os = "linux")]
#[test]
fn req_064_short_write_then_failure_across_chunks_keeps_prefix() {
    require_linux!();
    let dir = TempDir::new("req064-chunk-fail");
    // Each chunk cycles the alphabet from its own start (`A`, `M`, `a`), so
    // the three chunks and the three surviving bytes of the middle chunk are
    // distinguishable in the output. The middle chunk starts with `M`, so a
    // retry of the remaining bytes must start with `P`.
    let a = cycling_letters(b'A', 1024);
    let b = cycling_letters(b'M', 1024);
    let c = cycling_letters(b'a', 8);
    let source = format!("fn main() {{\n    print(\"{a}{b}{c}\");\n    print(\"next\");\n}}\n");
    let input = write_source(&dir, "case.rf", &source);
    build_ok(&dir, &input, "prog");

    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <fcntl.h>\n",
            "#include <errno.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "#include <stdio.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static size_t total = 0;\n",
            "static int stage = 0;\n",
            "static void note(const char *what, size_t offset, size_t req, ssize_t ret) {\n",
            "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "    if (!path) return;\n",
            "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
            "    if (fd >= 0) {\n",
            "        char line[160];\n",
            "        int len = snprintf(line, sizeof(line), \"%s %zu %zu %zd\\n\", what, offset, req, ret);\n",
            "        if (len > 0) { real_write(fd, line, (size_t)len); }\n",
            "        close(fd);\n",
            "    }\n",
            "}\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 1) {\n",
            "        if (stage == 0 && total >= 1024 && total < 2048) {\n",
            "            stage = 1;\n",
            "            ssize_t done = real_write(fd, buf, 3);\n",
            "            if (done > 0) { note(\"short\", total, count, done); total += (size_t)done; }\n",
            "            return done;\n",
            "        }\n",
            "        if (stage == 1) {\n",
            "            stage = 2;\n",
            "            int advanced = (((const unsigned char *)buf)[0] == 'P');\n",
            "            note(advanced ? \"fail\" : \"badbuf\", total, count, -1);\n",
            "            errno = EIO;\n",
            "            return -1;\n",
            "        }\n",
            "    }\n",
            "    ssize_t done = real_write(fd, buf, count);\n",
            "    if (fd == 1 && done > 0) total += (size_t)done;\n",
            "    return done;\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    // The first chunk is complete, the second keeps only the 3 bytes
    // accepted before the failure (`MNO`), the rest of that chunk is dropped,
    // and the third chunk, the newline, and the next print are written. The
    // log pins the exact requests: the 1024-byte write at offset 1024 that
    // accepted 3 bytes, then the retry of the remaining 1021 bytes at
    // cumulative offset 1027 that failed with -1. `badbuf` instead of `fail`
    // would mean the retry did not start at the fourth byte of the middle
    // chunk, so a retry that resent the whole chunk could not pass.
    let want = format!("{a}MNO{c}\nnext\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        want,
        "the failing middle chunk was not truncated exactly at its accepted prefix"
    );
    assert!(output.stderr.is_empty());
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines,
        vec!["short 1024 1024 3", "fail 1027 1021 -1"],
        "unexpected shim log: {log:?}"
    );
}

// REQ-064: the newline belongs to the chunk that holds it. A 1024-byte string fills the 1 KiB print
// buffer, so the newline is
// flushed in a later, separate write: the chunk that fails loses only the
// bytes of the string, and the newline and the next print are still written.
// A 1023-byte string plus its newline fits the buffer, so the newline is
// inside the failed chunk and is not written on its own.

#[cfg(target_os = "linux")]
#[test]
fn req_064_newline_belongs_to_its_chunk() {
    require_linux!();
    // The shim accepts three bytes of the first write to standard output,
    // then fails the retry with EIO; every later write passes through.
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <fcntl.h>\n",
        "#include <errno.h>\n",
        "#include <stdlib.h>\n",
        "#include <string.h>\n",
        "#include <stdio.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static size_t total = 0;\n",
        "static int stage = 0;\n",
        "static void note(const char *what, size_t offset, size_t req, ssize_t ret) {\n",
        "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
        "    if (!path) return;\n",
        "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
        "    if (fd >= 0) {\n",
        "        char line[160];\n",
        "        int len = snprintf(line, sizeof(line), \"%s %zu %zu %zd\\n\", what, offset, req, ret);\n",
        "        if (len > 0) { real_write(fd, line, (size_t)len); }\n",
        "        close(fd);\n",
        "    }\n",
        "}\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 1 && stage == 0) {\n",
        "        stage = 1;\n",
        "        ssize_t done = real_write(fd, buf, 3);\n",
        "        if (done > 0) { note(\"short\", total, count, done); total += (size_t)done; }\n",
        "        return done;\n",
        "    }\n",
        "    if (fd == 1 && stage == 1) {\n",
        "        stage = 2;\n",
        "        note(\"fail\", total, count, -1);\n",
        "        errno = EIO;\n",
        "        return -1;\n",
        "    }\n",
        "    ssize_t done = real_write(fd, buf, count);\n",
        "    if (fd == 1 && done > 0) total += (size_t)done;\n",
        "    return done;\n",
        "}\n",
    );
    // The first write is 1024 bytes in both cases: the whole string chunk
    // for 1024 bytes, and the string plus its newline for 1023 bytes. Both
    // therefore log the same two requests.
    for (tag, len, want) in [
        ("req064-newline-1024", 1024usize, "ABC\nnext\n"),
        ("req064-newline-1023", 1023usize, "ABCnext\n"),
    ] {
        let text = cycling_letters(b'A', len);
        let source = format!("fn main() {{\n    print(\"{text}\");\n    print(\"next\");\n}}\n");
        let (run, log) = run_with_write_shim(tag, &source, shim);
        assert_eq!(run.status, 0, "{tag}: stderr: {}", run.err());
        assert_eq!(run.out(), want, "{tag}: unexpected output");
        assert!(run.err().is_empty(), "{tag}: stderr: {}", run.err());
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(
            lines,
            vec!["short 0 1024 3", "fail 3 1021 -1"],
            "{tag}: unexpected shim log: {log:?}"
        );
    }
}

// REQ-064: a middle chunk whose write returns zero bytes ends that chunk
// without a diagnostic, and the later chunks of the same line, the newline,
// and the next print are still written. The shim reports
// success with zero bytes for the second 1 KiB chunk and passes every other
// write through.

#[cfg(target_os = "linux")]
#[test]
fn req_064_zero_progress_middle_chunk_keeps_later_chunks() {
    require_linux!();
    let a = cycling_letters(b'A', 1024);
    let b = cycling_letters(b'M', 1024);
    let c = cycling_letters(b'a', 8);
    let source = format!("fn main() {{\n    print(\"{a}{b}{c}\");\n    print(\"next\");\n}}\n");
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <fcntl.h>\n",
        "#include <stdlib.h>\n",
        "#include <string.h>\n",
        "#include <stdio.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static size_t total = 0;\n",
        "static int stage = 0;\n",
        "static void note(const char *what, size_t offset, size_t req, ssize_t ret) {\n",
        "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
        "    if (!path) return;\n",
        "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
        "    if (fd >= 0) {\n",
        "        char line[160];\n",
        "        int len = snprintf(line, sizeof(line), \"%s %zu %zu %zd\\n\", what, offset, req, ret);\n",
        "        if (len > 0) { real_write(fd, line, (size_t)len); }\n",
        "        close(fd);\n",
        "    }\n",
        "}\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 1 && stage == 0 && total >= 1024 && total < 2048) {\n",
        "        stage = 1;\n",
        "        note(\"zero\", total, count, 0);\n",
        "        return 0;\n",
        "    }\n",
        "    ssize_t done = real_write(fd, buf, count);\n",
        "    if (fd == 1 && done > 0) total += (size_t)done;\n",
        "    return done;\n",
        "}\n",
    );
    let (run, log) = run_with_write_shim("req064-zero-middle", &source, shim);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    let want = format!("{a}{c}\nnext\n");
    assert_eq!(
        run.out(),
        want,
        "the zero-progress middle chunk was dropped whole"
    );
    assert!(run.err().is_empty());
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines,
        vec!["zero 1024 1024 0"],
        "unexpected shim log: {log:?}"
    );
}

// REQ-064: when `poll` fails with an errno other than EINTR after a write
// returned EAGAIN, the attempt for that chunk ends without a diagnostic and
// the program continues; a later print still writes. The shim
// returns EAGAIN once, then makes poll fail with EINVAL.

#[cfg(target_os = "linux")]
#[test]
fn req_064_poll_non_eintr_failure_ends_the_chunk() {
    require_linux!();
    let shim = concat!(
        "#define _GNU_SOURCE\n",
        "#include <dlfcn.h>\n",
        "#include <unistd.h>\n",
        "#include <errno.h>\n",
        "#include <fcntl.h>\n",
        "#include <poll.h>\n",
        "#include <stdlib.h>\n",
        "#include <string.h>\n",
        "#include <stdio.h>\n",
        "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
        "static int (*real_poll)(struct pollfd *, nfds_t, int) = 0;\n",
        "static int eagain_once = 0;\n",
        "static void note(const char *what) {\n",
        "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
        "    if (!path) return;\n",
        "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
        "    if (fd >= 0) { real_write(fd, what, strlen(what)); close(fd); }\n",
        "}\n",
        "int poll(struct pollfd *fds, nfds_t n, int timeout) {\n",
        "    if (!real_poll) real_poll = (int (*)(struct pollfd *, nfds_t, int))dlsym(RTLD_NEXT, \"poll\");\n",
        "    (void)fds; (void)n; (void)timeout;\n",
        "    note(\"poll-fail\\n\");\n",
        "    errno = EINVAL;\n",
        "    return -1;\n",
        "}\n",
        "ssize_t write(int fd, const void *buf, size_t count) {\n",
        "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
        "    if (fd == 1 && !eagain_once) { eagain_once = 1; note(\"eagain\\n\"); errno = EAGAIN; return -1; }\n",
        "    return real_write(fd, buf, count);\n",
        "}\n",
    );
    let (run, log) = run_with_write_shim(
        "req064-poll-fail",
        "fn main() {\n    print(\"lost\");\n    print(\"next\");\n}\n",
        shim,
    );
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "next\n");
    assert!(run.err().is_empty());
    assert!(
        log.contains("eagain"),
        "the shim did not inject EAGAIN: {log:?}"
    );
    assert!(log.contains("poll-fail"), "poll was not called: {log:?}");
}

// REQ-061: the decimal digits of an Int cross the print buffer boundary at
// every offset. 1,003, 1,004 and 1,005 ASCII bytes followed by the smallest
// Int put the value's 20 digits and the newline at the flush boundaries
// ; the bytes must be reassembled exactly.

#[cfg(target_os = "linux")]
#[test]
fn req_061_int_digits_cross_the_buffer_boundary() {
    require_linux!();
    for pad in [1_003usize, 1_004, 1_005] {
        let pad_text = "x".repeat(pad);
        let source = format!(
            "fn main() {{\n    let min: Int = -9223372036854775807 - 1;\n    print(\"{pad_text}\", min);\n}}\n"
        );
        let run = run_source(&format!("req061-boundary-{pad}"), &source);
        let want = format!("{pad_text}-9223372036854775808\n");
        assert_ran(&run, 0, &want);
    }
}

// REQ-064: a write that makes no progress (returns zero bytes) ends that
// write attempt without a diagnostic, and the program continues: a later
// print still writes normally. The first line is an empty print(), exactly
// one byte, so the failed attempt covers the whole line.

#[cfg(target_os = "linux")]
#[test]
fn req_064_zero_progress_write_ends_the_attempt() {
    require_linux!();
    let dir = TempDir::new("req064-zero-write");
    let source = "fn main() {\n    print();\n    print(\"second\");\n}\n";
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");

    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <fcntl.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static int zeroed = 0;\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 1 && !zeroed) {\n",
            "        zeroed = 1;\n",
            "        const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "        if (path) { int f = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666); if (f >= 0) { real_write(f, \"zero\\n\", 5); close(f); } }\n",
            "        return 0;\n",
            "    }\n",
            "    return real_write(fd, buf, count);\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "second\n");
    assert!(output.stderr.is_empty());
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    assert!(
        log.contains("zero"),
        "the shim did not inject a zero-byte write: {log:?}"
    );
}

// REQ-064: a write that returns EAGAIN is retried after poll() reports the
// descriptor writable. A preloaded shim makes the first write fail with
// EAGAIN and logs the poll call.

#[cfg(target_os = "linux")]
#[test]
fn req_064_eagain_write_waits_for_poll_and_retries() {
    require_linux!();
    let dir = TempDir::new("req064-eagain");
    let source = "fn main() {\n    print(\"after eagain\");\n}\n";
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");

    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <errno.h>\n",
            "#include <fcntl.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "#include <poll.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static int (*real_poll)(struct pollfd *, nfds_t, int) = 0;\n",
            "static int eagain_done = 0;\n",
            "static void note(const char *what) {\n",
            "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "    if (!path) return;\n",
            "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
            "    if (fd >= 0) { real_write(fd, what, strlen(what)); close(fd); }\n",
            "}\n",
            "int poll(struct pollfd *fds, nfds_t n, int timeout) {\n",
            "    if (!real_poll) real_poll = (int (*)(struct pollfd *, nfds_t, int))dlsym(RTLD_NEXT, \"poll\");\n",
            "    note(\"poll\\n\");\n",
            "    return real_poll(fds, n, timeout);\n",
            "}\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 1 && !eagain_done) { eagain_done = 1; note(\"eagain\\n\"); errno = EAGAIN; return -1; }\n",
            "    return real_write(fd, buf, count);\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "after eagain\n");
    assert!(output.stderr.is_empty());
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    assert!(
        log.contains("eagain"),
        "the shim did not inject EAGAIN: {log:?}"
    );
    assert!(
        log.contains("poll"),
        "the runtime did not call poll after EAGAIN: {log:?}"
    );
}

// REQ-064: a line longer than the print buffer is written in chunks; a
// short write in the middle of the chunked print must still reassemble the
// complete line.

#[cfg(target_os = "linux")]
#[test]
fn req_064_short_write_recovers_across_chunked_print() {
    require_linux!();
    let dir = TempDir::new("req064-chunk-short");
    // The line is 2500 bytes: over two 1 KiB chunks. Every four bytes are a
    // distinct digit block, so a byte repeated or dropped at a chunk or retry
    // boundary (for example re-writing half of a middle chunk) changes the
    // output; 2500 identical bytes would hide that.
    let text: String = (0..625).map(|index| format!("{index:04}")).collect();
    assert_eq!(text.len(), 2_500);
    let source = format!("fn main() {{\n    print(\"{text}\");\n}}\n");
    let input = write_source(&dir, "case.rf", &source);
    build_ok(&dir, &input, "prog");

    // The shim records the cumulative bytes accepted before each write and
    // cuts the first write inside the second 1 KiB chunk in half. It logs the
    // short write as "short <offset> <requested> <returned>", so the test
    // proves the middle chunk itself was shortened and the complete line was
    // reassembled byte for byte. Without the cut
    // the test cannot pass.
    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <fcntl.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "#include <stdio.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static size_t total = 0;\n",
            "static int cut = 0;\n",
            "static void note(const char *what, size_t offset, size_t req, size_t ret) {\n",
            "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "    if (!path) return;\n",
            "    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
            "    if (fd >= 0) {\n",
            "        char line[128];\n",
            "        int len = snprintf(line, sizeof(line), \"%s %zu %zu %zu\\n\", what, offset, req, ret);\n",
            "        if (len > 0) { real_write(fd, line, (size_t)len); }\n",
            "        close(fd);\n",
            "    }\n",
            "}\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 1 && !cut && count > 2 && total >= 1024 && total < 2048) {\n",
            "        cut = 1;\n",
            "        size_t half = count / 2;\n",
            "        ssize_t done = real_write(fd, buf, half);\n",
            "        if (done > 0) { note(\"short\", total, count, (size_t)done); total += (size_t)done; }\n",
            "        return done;\n",
            "    }\n",
            "    ssize_t done = real_write(fd, buf, count);\n",
            "    if (fd == 1 && done > 0) { total += (size_t)done; }\n",
            "    return done;\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        format!("{text}\n").into_bytes(),
        "the chunked line was not reassembled byte for byte"
    );
    assert!(output.stderr.is_empty());

    // Exactly one short write was injected, inside the second 1 KiB chunk:
    // the offset is the cumulative bytes accepted before that write, so the
    // cut lies between byte 1024 and byte 2048 of the line.
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    let mut short_writes = Vec::new();
    for line in log.lines() {
        let mut fields = line.split_whitespace();
        if fields.next() != Some("short") {
            continue;
        }
        let offset: usize = fields
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("bad shim log line: {line:?}"));
        let requested: usize = fields
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("bad shim log line: {line:?}"));
        let returned: usize = fields
            .next()
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("bad shim log line: {line:?}"));
        assert!(
            (1024..2048).contains(&offset),
            "the short write was not inside the second chunk: {line:?}"
        );
        assert!(
            returned > 0 && returned < requested,
            "the shim logged a non-short write: {line:?}"
        );
        short_writes.push((offset, requested, returned));
    }
    assert_eq!(
        short_writes.len(),
        1,
        "the shim must inject exactly one short write in the middle chunk: {log:?}"
    );
}

// REQ-064, REQ-056: a write to a regular file past RLIMIT_FSIZE raises
// SIGXFSZ, whose default action would kill the process before the write's
// EFBIG error is handled. The generated program ignores SIGXFSZ like
// SIGPIPE, so the failed write ends that attempt and execution continues:
// a print that hits the limit leaves the status 0 with no diagnostic, a
// trap after it still reports and exits 70 (its stderr is a pipe), and a
// trap whose own diagnostic hits the limit still exits 70.

#[cfg(target_os = "linux")]
#[test]
fn req_064_file_size_limit_write_failure_does_not_kill_the_program() {
    require_linux!();
    let dir = TempDir::new("req064-fsize");

    // Row 1: stdout is a regular file under RLIMIT_FSIZE 0; the write fails
    // with EFBIG and the program continues to exit 0 with no diagnostic.
    let source = "fn main() {\n    print(1);\n}\n";
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let out_file = fs::File::create(dir.join("out")).expect("create out");
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg("ulimit -c 0; ulimit -f 0; exec ./prog")
        .current_dir(dir.path())
        .stdout(out_file)
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("run prog under a file size limit");
    assert_eq!(
        output.status.code(),
        Some(0),
        "a write past RLIMIT_FSIZE must not kill the program: {:?}, stderr: {:?}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "a failed write must not write a diagnostic: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(dir.join("out")).expect("read out").len(),
        0,
        "no byte of the line fits the limit"
    );

    // Row 2: the print fails with EFBIG, then a division trap is reported on
    // the stderr pipe with status 70.
    let source = concat!(
        "fn main() {\n",
        "    print(1);\n",
        "    print(1 / 0);\n",
        "}\n",
    );
    let input = write_source(&dir, "trap.rf", source);
    build_ok(&dir, &input, "trapprog");
    let out_file = fs::File::create(dir.join("trapout")).expect("create trapout");
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg("ulimit -c 0; ulimit -f 0; exec ./trapprog")
        .current_dir(dir.path())
        .stdout(out_file)
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("run trapprog under a file size limit");
    assert_eq!(
        output.status.code(),
        Some(70),
        "a trap after a failed write must still exit 70: {:?}, stderr: {:?}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at trap.rf:3:13\n"
    );

    // Row 3: the trap's own diagnostic goes to a regular file under
    // RLIMIT_FSIZE 0; the write fails, yet the process still exits 70.
    let source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let input = write_source(&dir, "stderrtrap.rf", source);
    build_ok(&dir, &input, "stderrtrapprog");
    let err_file = fs::File::create(dir.join("errout")).expect("create errout");
    let output = std::process::Command::new("bash")
        .arg("-c")
        .arg("ulimit -c 0; ulimit -f 0; exec ./stderrtrapprog")
        .current_dir(dir.path())
        .stdout(std::process::Stdio::piped())
        .stderr(err_file)
        .output()
        .expect("run stderrtrapprog under a file size limit");
    assert_eq!(
        output.status.code(),
        Some(70),
        "a trap whose diagnostic cannot be written must still exit 70: {:?}",
        output.status
    );
    assert!(
        output.stdout.is_empty(),
        "stdout: {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        fs::read(dir.join("errout")).expect("read errout").len(),
        0,
        "no byte of the diagnostic fits the limit"
    );
}

// REQ-056: the trap diagnostic is written to standard error with the same
// bytes-and-order contract as print output (REQ-064). When standard error
// cannot take the bytes (a full device), the attempt ends, the exit status
// is still 70, and nothing else is written. A trap whose standard error is a
// full device must keep any earlier stdout output.

#[cfg(target_os = "linux")]
#[test]
fn req_056_trap_diagnostic_write_failure_keeps_status_70() {
    require_linux!();
    let dir = TempDir::new("req056-stderr-full");
    let source = concat!(
        "fn main() {\n",
        "    print(\"before\");\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let full = fs::File::options()
        .write(true)
        .open("/dev/full")
        .expect("open /dev/full");
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .stderr(full)
        .output()
        .expect("run prog with a full standard error");
    assert_eq!(
        output.status.code(),
        Some(70),
        "a trap with an unwritable standard error must still exit 70: {:?}",
        output.status
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\n",
        "earlier stdout output must be kept"
    );
}

// REQ-056: a trap diagnostic written to a closed pipe on standard error must
// not be killed by SIGPIPE before the exit: SIGPIPE is ignored at the
// program's entry, so the write returns EPIPE, the attempt ends, and the
// process still exits with status 70.

#[cfg(target_os = "linux")]
#[test]
fn req_056_trap_diagnostic_to_a_closed_pipe_still_exits_70() {
    require_linux!();
    let dir = TempDir::new("req056-stderr-pipe");
    let source = concat!(
        "fn main() {\n",
        "    print(\"before\");\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let (reader, writer) = std::io::pipe().expect("create a pipe");
    drop(reader);
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .stderr(std::process::Stdio::from(writer))
        .stdout(std::process::Stdio::piped())
        .output()
        .expect("run prog with a closed standard-error pipe");
    assert_eq!(
        output.status.code(),
        Some(70),
        "SIGPIPE must not kill the trap path: {:?}",
        output.status
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\n",
        "earlier stdout output must be kept"
    );
}

// REQ-056: a short write on standard error is retried until the whole trap
// line is written. The shim accepts at most four bytes per write and logs
// each requested/returned length, so the test proves the short writes
// happened; the stderr captured by the parent must carry the complete line.

#[cfg(target_os = "linux")]
#[test]
fn req_056_trap_diagnostic_short_write_on_stderr_is_retried() {
    require_linux!();
    let dir = TempDir::new("req056-stderr-short");
    let source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");

    let shim = dir.join("shim.c");
    fs::write(
        &shim,
        concat!(
            "#define _GNU_SOURCE\n",
            "#include <dlfcn.h>\n",
            "#include <unistd.h>\n",
            "#include <fcntl.h>\n",
            "#include <stdlib.h>\n",
            "#include <string.h>\n",
            "#include <stdio.h>\n",
            "static ssize_t (*real_write)(int, const void *, size_t) = 0;\n",
            "static void note(int fd, size_t req, size_t ret) {\n",
            "    const char *path = getenv(\"REEF_WRITE_SHIM_LOG\");\n",
            "    if (!path) return;\n",
            "    int log = open(path, O_WRONLY | O_CREAT | O_APPEND, 0666);\n",
            "    if (log >= 0) {\n",
            "        char line[128];\n",
            "        int len = snprintf(line, sizeof(line), \"short %d %zu %zu\\n\", fd, req, ret);\n",
            "        if (len > 0) { real_write(log, line, (size_t)len); }\n",
            "        close(log);\n",
            "    }\n",
            "}\n",
            "ssize_t write(int fd, const void *buf, size_t count) {\n",
            "    if (!real_write) real_write = (ssize_t (*)(int, const void *, size_t))dlsym(RTLD_NEXT, \"write\");\n",
            "    if (fd == 2 && count > 4) {\n",
            "        size_t quarter = count / 4;\n",
            "        ssize_t done = real_write(fd, buf, quarter);\n",
            "        if (done > 0) note(fd, count, (size_t)done);\n",
            "        return done;\n",
            "    }\n",
            "    return real_write(fd, buf, count);\n",
            "}\n",
        ),
    )
    .expect("write the write shim");
    let shim_so = dir.join("shim.so");
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o"])
        .arg(&shim_so)
        .arg(&shim)
        .arg("-ldl")
        .status()
        .expect("run cc for the shim");
    assert!(status.success(), "cc could not build the write shim");

    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .env("LD_PRELOAD", "./shim.so")
        .env("REEF_WRITE_SHIM_LOG", "shim.log")
        .output()
        .expect("run prog with the shim");
    assert_eq!(output.status.code(), Some(70), "trap exit status");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at case.rf:3:13\n"
    );
    let log = fs::read_to_string(dir.join("shim.log")).expect("read the shim log");
    let mut entries = 0;
    for line in log.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(fields.first().copied(), Some("short"), "{line:?}");
        let fd: i32 = fields[1].parse().expect("fd");
        let requested: usize = fields[2].parse().expect("requested");
        let returned: usize = fields[3].parse().expect("returned");
        assert_eq!(fd, 2, "only standard error was shortened: {line:?}");
        assert!(returned > 0 && returned < requested, "{line:?}");
        entries += 1;
    }
    assert!(
        entries >= 2,
        "the shim did not force repeated short writes on stderr: {log:?}"
    );
}

// REQ-064: a write to a pipe whose reader has closed must not kill the
// program by SIGPIPE. The read end is closed before the child starts, so
// write returns EPIPE and the program continues to its next statement: a
// following division by zero still traps with status 70.

#[cfg(target_os = "linux")]
#[test]
fn req_064_closed_stdout_pipe_does_not_kill_the_program() {
    require_linux!();
    let dir = TempDir::new("req064-sigpipe");
    let source = concat!(
        "fn main() {\n",
        "    print(\"first\");\n",
        "    let zero: Int = 0;\n",
        "    print(1 / zero);\n",
        "}\n",
    );
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");

    let (reader, writer) = std::io::pipe().expect("create a pipe");
    drop(reader); // close the read end before the child writes
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .stdout(std::process::Stdio::from(writer))
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("run prog with a closed stdout pipe");
    assert_eq!(
        output.status.code(),
        Some(70),
        "SIGPIPE killed the program instead of letting it continue: {:?}",
        output.status
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at case.rf:4:13\n",
        "stderr: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// REQ-088: the object file is deterministic across compiler processes, not
// only within one process: two separate `reef build` runs with the same
// source, input path, and host must hand byte-identical objects to the
// linker. A cc stand-in saves the object it receives and exits
// 1, so the link fails and the scratch directory is cleaned.

#[cfg(target_os = "linux")]
#[test]
fn req_088_object_bytes_are_identical_across_processes() {
    require_linux!();
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("req088-cross-process");
    let source = concat!(
        "fn pick(n: Int) -> Int {\n",
        "    if n < 0 {\n",
        "        return 0 - n;\n",
        "    }\n",
        "    n\n",
        "}\n",
        "fn main() {\n",
        "    let a = pick(3);\n",
        "    let b = pick(0 - 4);\n",
        "    print(\"a=\", a, \" b=\", b, \" sum=\", a + b);\n",
        "}\n",
    );
    let input = write_source(&dir, "same.rf", source);

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    fs::write(
        &cc,
        "#!/bin/sh\ncp \"$3\" \"$REEF_SAVE_OBJECT\" || exit 1\nexit 1\n",
    )
    .expect("write cc stand-in");
    fs::set_permissions(&cc, fs::Permissions::from_mode(0o755)).expect("make cc executable");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    for name in ["first.o", "second.o"] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_reef"))
            .current_dir(dir.path())
            .args(["build", &input, "-o", "prog"])
            .env("PATH", &path)
            .env("REEF_SAVE_OBJECT", name)
            .output()
            .expect("run reef");
        assert_eq!(
            output.status.code(),
            Some(1),
            "the stand-in link should fail: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            dir.join(name).is_file(),
            "the cc stand-in did not see the object for {name}: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let first = fs::read(dir.join("first.o")).expect("read first object");
    let second = fs::read(dir.join("second.o")).expect("read second object");
    assert!(!first.is_empty(), "the object is empty");
    assert_eq!(
        first, second,
        "two compiler processes produced different objects for the same source and path"
    );
    // The failed links leave no output or temporary files behind.
    // entries() is sorted: "same.rf" sorts before "second.o".
    assert_eq!(dir.entries(), vec!["bin", "first.o", "same.rf", "second.o"]);
}

// REQ-002, REQ-056: runtime trap columns count Unicode scalar values, not
// UTF-8 bytes, and a tab counts as one column; CRLF is one line break. The
// division sits after a tab, a string argument with a multibyte character,
// and a comma, at line 2 column 15 (byte-based counting would say 17).

#[cfg(target_os = "linux")]
#[test]
fn req_002_trap_column_counts_scalar_values() {
    require_linux!();
    let dir = TempDir::new("req002-trap-column");
    let source = "fn main() {\r\n\tprint(\"中\", 1 / 0);\r\n}\r\n";
    fs::write(dir.join("case.rf"), source).expect("write source");
    build_ok(&dir, "case.rf", "prog");
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .output()
        .expect("run prog");
    assert_eq!(output.status.code(), Some(70));
    assert_eq!(output.stdout, b"", "nothing is printed before the trap");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at case.rf:2:15\n"
    );
}

// REQ-090: a runtime trap message also escapes a source path that contains
// a line feed: the trap line must stay one line and show the escaped path.

#[cfg(target_os = "linux")]
#[test]
fn req_090_trap_message_escapes_the_source_path() {
    require_linux!();
    let dir = TempDir::new("req090-trap-escape");
    let name = "line\nbreak.rf";
    let source = "fn main() {\n    let zero: Int = 0;\n    print(1 / zero);\n}\n";
    fs::write(dir.join(name), source).expect("write source");
    build_ok(&dir, name, "prog");
    let output = std::process::Command::new("./prog")
        .current_dir(dir.path())
        .output()
        .expect("run prog");
    assert_eq!(output.status.code(), Some(70));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: runtime trap: division by zero at line\\nbreak.rf:3:13\n",
        "stderr: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// REQ-042: the 1024-parameter limit is the largest accepted declaration, and
// a real call to it must pass arguments across the System V register and
// stack boundaries: the first six in registers, the rest on the stack.

#[test]
fn req_042_max_parameters_call_and_run() {
    require_linux!();
    let count = reef::sema::MAX_FUNCTION_PARAMETERS as usize;
    let mut source = String::from("fn big(");
    for index in 0..count {
        if index > 0 {
            source.push_str(", ");
        }
        source.push_str(&format!("p{index}: Int"));
    }
    source.push_str(") {\n");
    source.push_str("    print(p0, \" \", p5, \" \", p6, \" \", p1023);\n");
    source.push_str("}\n\nfn main() {\n    big(");
    for index in 0..count {
        if index > 0 {
            source.push_str(", ");
        }
        source.push_str(&(index + 1).to_string());
    }
    source.push_str(");\n}\n");
    let run = run_source("req042-max-params", &source);
    assert_ran(&run, 0, "1 6 7 1024\n");
}

// REQ-029: the while condition is re-evaluated only when an iteration reaches
// the end of the block or continues; break and return leave without another
// evaluation, and a false condition adds exactly one final check.

#[test]
fn req_029_while_condition_reevaluation() {
    require_linux!();
    let source = concat!(
        "fn cond() -> Bool {\n",
        "    print(\"check\");\n",
        "    true\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    while cond() { break; }\n",
        "    print(\"--\");\n",
        "    while cond() { return; }\n",
        "    print(\"unreachable\");\n",
        "}\n",
    );
    let run = run_source("req029-recheck", source);
    assert_ran(&run, 0, "check\n--\ncheck\n");
}

// A repaired parameter assignment places the shadowing mutable local at the
// start of the function body, so a loop that assigns the parameter counts
// down and terminates. Placing the shadow immediately before the assignment
// inside the loop would reset the value every pass and never finish; the
// timeout turns that failure into a test failure instead of a hang.
#[test]
fn repaired_parameter_shadow_terminates() {
    require_linux!();
    let source = concat!(
        "fn countdown(n: Int) -> Int {\n",
        "    let mut n = n;\n",
        "    while n > 0 {\n",
        "        n = n - 1;\n",
        "    }\n",
        "    n\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(countdown(3));\n",
        "}\n",
    );
    let dir = TempDir::new("repaired-param-shadow");
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    let run = run_program_with_timeout(&dir.join("prog"), std::time::Duration::from_secs(10))
        .expect("the repaired program should finish");
    assert_ran(&run, 0, "0\n");
}

// M2 step 04, RFC 0007 REQ-002: under --edition=m2 the explicit `discard expr;`
// statement evaluates its expression once, drops the value, and traps exactly
// where the expression traps; the value is not printed and no later statement
// runs after a trap. The M1 edition has no discard statement and rejects the
// same source as syntax.
#[test]
fn m2_discard_statement_evaluates_and_drops_the_value() {
    require_linux!();
    let dir = TempDir::new("m2-discard");
    let source = concat!(
        "fn tick() -> Int {\n",
        "    print(\"tick\");\n",
        "    7\n",
        "}\n",
        "fn main() {\n",
        "    discard tick();\n",
        "    discard 1 + 2;\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let input = write_source(&dir, "discard.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 should build the discard: {}",
        built.err()
    );
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "tick\ndone\n");

    // A trap inside the discarded expression ends the program before any
    // later statement, with the trap reported at the division.
    let trap_source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    discard 1 / zero;\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let trap_input = write_source(&dir, "trap.rf", trap_source);
    let trap_built = reef(&dir, &["build", &trap_input, "--edition=m2", "-o", "trap"]);
    assert_eq!(
        trap_built.status,
        0,
        "M2 should build: {}",
        trap_built.err()
    );
    let trap_run = run_program(&dir.join("trap"));
    assert_trapped(
        &trap_run,
        "",
        "error: runtime trap: division by zero at trap.rf:3:15\n",
    );

    // The M1 control rejects the discard statement as syntax.
    let m1 = reef(&dir, &["build", &input, "-o", "m1"]);
    assert_eq!(m1.status, 1, "M1 should reject the discard statement");
    assert!(m1.err().contains("error[E0201]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());
}

// M2 step 04, RFC 0007 REQ-001: a value `if` evaluates its condition once and
// evaluates only the selected branch's tail. The condition and a branch each
// print a side effect so a duplicate or misplaced evaluation is visible, the
// skipped branch's effect never runs (even a trap), and the selected value
// joins into the initializer. The M1 edition rejects `if` as a value as
// syntax.
#[test]
fn m2_if_expression_evaluates_once_in_taken_and_skipped_paths() {
    require_linux!();
    let dir = TempDir::new("m2-if-eval");
    let source = concat!(
        "fn cond(tag: Int) -> Bool {\n",
        "    print(\"cond\", tag);\n",
        "    tag > 0\n",
        "}\n",
        "fn branch(tag: Int) -> Int {\n",
        "    print(\"branch\", tag);\n",
        "    tag * 10\n",
        "}\n",
        "fn main() {\n",
        "    let taken = if cond(1) { branch(2) } else { branch(3) };\n",
        "    print(taken);\n",
        "    let skipped = if cond(0) { branch(2) } else { branch(3) };\n",
        "    print(skipped);\n",
        "    let mut i = 0;\n",
        "    let nested = if cond(1) { if cond(0) { branch(4) } else { branch(5) } } else { branch(6) };\n",
        "    print(nested);\n",
        "    i = i + 1;\n",
        "    print(i);\n",
        "}\n",
    );
    let input = write_source(&dir, "if_eval.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 should build the value if: {}",
        built.err()
    );
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(
        &run,
        0,
        concat!(
            "cond1\nbranch2\n20\n",
            "cond0\nbranch3\n30\n",
            "cond1\ncond0\nbranch5\n50\n",
            "1\n",
        ),
    );

    // A trap in the skipped branch does not run; the selected branch's value
    // is used, and a trap in the taken branch stops before later statements.
    let trap_source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    let safe = if true { 5 } else { 1 / zero };\n",
        "    print(safe);\n",
        "    let boom = if false { 5 } else { 1 / zero };\n",
        "    print(boom);\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let trap_input = write_source(&dir, "if_trap.rf", trap_source);
    let trap_built = reef(&dir, &["build", &trap_input, "--edition=m2", "-o", "trap"]);
    assert_eq!(
        trap_built.status,
        0,
        "M2 should build the value if: {}",
        trap_built.err()
    );
    let trap_run = run_program(&dir.join("trap"));
    assert_trapped(
        &trap_run,
        "5\n",
        "error: runtime trap: division by zero at if_trap.rf:5:40\n",
    );

    // The M1 control rejects the value `if` as syntax at the `if`.
    let m1 = reef(&dir, &["build", &input, "-o", "m1"]);
    assert_eq!(m1.status, 1, "M1 should reject if as a value");
    assert!(m1.err().contains("error[E0201]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());
}

// M2 step 04, RFC 0007 REQ-001: under --edition=m2 a block is an expression
// whose tail is its value. A value block in an initializer, an operand and a
// branch tail runs its statements once and yields its tail; a statement
// block before another statement runs and discards its value; a trap in the
// selected block stops before later statements. The M1 edition rejects a
// block where an expression is expected as syntax.
#[test]
fn m2_value_blocks_evaluate_and_yield_their_tail() {
    require_linux!();
    let dir = TempDir::new("m2-value-block");
    let source = concat!(
        "fn tick(tag: Int) -> Int {\n",
        "    print(\"tick\", tag);\n",
        "    tag\n",
        "}\n",
        "fn main() {\n",
        "    let chosen = { let a = tick(1); { a + tick(2) } };\n",
        "    print(chosen);\n",
        "    print({ 3 } + { tick(4) });\n",
        "    { print(\"block\"); }\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let input = write_source(&dir, "block.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 should build the value blocks: {}",
        built.err()
    );
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    // `print({ 3 } + { tick(4) })` evaluates both arguments left to right
    // before printing, so `tick4` is printed before the sum `7`.
    assert_ran(&run, 0, "tick1\ntick2\n3\ntick4\n7\nblock\ndone\n");

    // A trap in a value block stops before later statements and reports at
    // the division.
    let trap_source = concat!(
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    let x = { 1 / zero };\n",
        "    print(x);\n",
        "    print(\"never\");\n",
        "}\n",
    );
    let trap_input = write_source(&dir, "trap.rf", trap_source);
    let trap_built = reef(&dir, &["build", &trap_input, "--edition=m2", "-o", "trap"]);
    assert_eq!(
        trap_built.status,
        0,
        "M2 should build the trap block: {}",
        trap_built.err()
    );
    let trap_run = run_program(&dir.join("trap"));
    assert_trapped(
        &trap_run,
        "",
        "error: runtime trap: division by zero at trap.rf:3:17\n",
    );

    // The M1 control rejects the block expression as syntax.
    let m1 = reef(&dir, &["build", &input, "-o", "m1"]);
    assert_eq!(m1.status, 1, "M1 should reject the value block");
    assert!(m1.err().contains("error[E0201]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());
}

// M2, RFC 0007 REQ-011: under --edition=m2 parentheses affect grouping only,
// never validity. A parenthesised print call is a statement and a
// parenthesised string literal is still a direct print argument; both run in
// source order with normal exit status. The M1 edition keeps rejecting
// (print(1)); as E0202 and print(("x")) as E1109.
#[test]
fn m2_grouped_calls_are_statements_and_print_strings() {
    require_linux!();
    let dir = TempDir::new("m2-grouping");
    let source = concat!(
        "fn tick() -> Int {\n",
        "    print(\"tick\");\n",
        "    7\n",
        "}\n",
        "fn main() {\n",
        "    (print(1));\n",
        "    ((print(2)));\n",
        "    print((\"x\"), (3));\n",
        "    print(((\"y\")));\n",
        "    (if true { print(4); } else { print(5); })\n",
        "    ({ print(6); })\n",
        "    discard (tick());\n",
        "    print(\"done\");\n",
        "}\n",
    );
    let input = write_source(&dir, "grouped.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 should build the grouped calls: {}",
        built.err()
    );
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "1\n2\nx3\ny\n4\n6\ntick\ndone\n");

    // The M1 control rejects the grouped print statement as E0202 at the
    // opening parenthesis, without writing an executable.
    let first = write_source(&dir, "grouped_m1.rf", "fn main() {\n    (print(1));\n}\n");
    let m1 = reef(&dir, &["build", &first, "-o", "m1"]);
    assert_eq!(
        m1.status, 1,
        "M1 should reject the parenthesised print statement"
    );
    assert!(m1.err().contains("error[E0202]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());

    // The parenthesised string print argument stays E1109 under M1.
    let second = write_source(
        &dir,
        "grouped_string_m1.rf",
        "fn main() {\n    print((\"x\"));\n}\n",
    );
    let m1 = reef(&dir, &["build", &second, "-o", "m1"]);
    assert_eq!(m1.status, 1, "M1 should reject the parenthesised string");
    assert!(m1.err().contains("error[E1109]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());
}

// M2 step 05, RFC 0006 REQ-001/REQ-007: nominal two-field records build to
// native executables, pass and return by value through functions, copy on
// `let` and assignment, and project their fields. The M1 edition rejects
// the same source as syntax.
#[test]
fn m2_records_pass_and_return_through_aot() {
    require_linux!();
    let dir = TempDir::new("m2-records-basic");
    let source = concat!(
        "record Pair { left: Int, right: Int }\n",
        "fn make(a: Int, b: Int) -> Pair { Pair(left: a, right: b) }\n",
        "fn sum(p: Pair) -> Int { p.left + p.right }\n",
        "fn swap(p: Pair) -> Pair { Pair(left: p.right, right: p.left) }\n",
        "fn bump(p: Pair) -> Pair { Pair(left: p.left + 1, right: p.right + 10) }\n",
        "fn main() {\n",
        "    let p = make(3, 4);\n",
        "    let q = swap(p);\n",
        "    print(q.left, \":\", q.right);\n",
        "    let r = bump(p);\n",
        "    print(p.left, \":\", p.right);\n",
        "    print(r.left, \":\", r.right);\n",
        "    let mut m = make(1, 2);\n",
        "    m = make(m.right, m.left + 5);\n",
        "    print(m.left, \":\", m.right);\n",
        "    let w = sum(p) + sum(q) + sum(r);\n",
        "    print(w);\n",
        "}\n",
    );
    let input = write_source(&dir, "pair.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 should build the record program: {}",
        built.err()
    );
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "4:3\n3:4\n4:14\n2:6\n32\n");

    // The M1 control rejects `.` in `pair.rf` as E0101 during lexing, and
    // rejects a dot-free record declaration as syntax with E0201.
    let m1 = reef(&dir, &["build", &input, "-o", "m1"]);
    assert_eq!(m1.status, 1, "M1 should reject the record program");
    assert!(m1.err().contains("error[E0101]"), "{}", m1.err());
    assert!(!dir.join("m1").exists());
    let decl_only = write_source(
        &dir,
        "decl_only.rf",
        "record Pair { left: Int, right: Int }\nfn main() { }\n",
    );
    let m1_decl = reef(&dir, &["build", &decl_only, "-o", "m1_decl"]);
    assert_eq!(m1_decl.status, 1, "M1 should reject record syntax");
    assert!(m1_decl.err().contains("error[E0201]"), "{}", m1_decl.err());
    assert!(!dir.join("m1_decl").exists());
}

// M2 step 05, RFC 0006 REQ-006: field values are evaluated once in written
// order, and nested records and projections compose. A mutation of one
// binding never touches a copy made from it.
#[test]
fn m2_nested_records_evaluate_fields_left_to_right() {
    require_linux!();
    let dir = TempDir::new("m2-records-order");
    let source = concat!(
        "record Inner { a: Int, b: Int }\n",
        "record Outer { tag: Bool, inner: Inner, n: Int }\n",
        "fn field(tag: Int) -> Int {\n",
        "    print(\"f\", tag);\n",
        "    tag * 10\n",
        "}\n",
        "fn flag() -> Bool {\n",
        "    print(\"flag\");\n",
        "    true\n",
        "}\n",
        "fn rebuild(o: Outer, x: Int) -> Outer {\n",
        "    Outer(tag: o.tag, inner: Inner(a: x, b: o.inner.b), n: o.n)\n",
        "}\n",
        "fn main() {\n",
        "    let o = Outer(tag: flag(), inner: Inner(a: field(1), b: field(2)), n: field(3));\n",
        "    print(o.tag);\n",
        "    print(o.inner.a, \":\", o.inner.b);\n",
        "    print(o.n);\n",
        "    let copy = o;\n",
        "    let changed = rebuild(o, 99);\n",
        "    print(o.inner.a);\n",
        "    print(copy.inner.a);\n",
        "    print(changed.inner.a, \":\", changed.inner.b);\n",
        "    let nested = rebuild(Outer(tag: false, inner: Inner(a: 5, b: 6), n: 7), 8);\n",
        "    print(nested.inner.a);\n",
        "}\n",
    );
    let input = write_source(&dir, "nested.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "M2 should build: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(
        &run,
        0,
        "flag\nf1\nf2\nf3\ntrue\n10:20\n30\n10\n10\n99:20\n8\n",
    );
}

// M2 step 05, RFC 0006 REQ-007: record values join in `if` expressions,
// update through loops as whole records, and return early from functions.
#[test]
fn m2_records_flow_through_loops_ifs_and_returns() {
    require_linux!();
    let dir = TempDir::new("m2-records-flow");
    let source = concat!(
        "record Counter { count: Int, limit: Int }\n",
        "fn choose(b: Bool) -> Counter {\n",
        "    if b { Counter(count: 10, limit: 3) } else { Counter(count: 5, limit: 2) }\n",
        "}\n",
        "fn step(c: Counter) -> Counter {\n",
        "    Counter(count: c.count + 1, limit: c.limit)\n",
        "}\n",
        "fn main() {\n",
        "    let mut c = choose(true);\n",
        "    let snapshot = c;\n",
        "    let mut i = 0;\n",
        "    while i < c.limit {\n",
        "        c = step(c);\n",
        "        i = i + 1;\n",
        "    }\n",
        "    print(c.count);\n",
        "    print(snapshot.count);\n",
        "    let d = choose(false);\n",
        "    print(d.count, \":\", d.limit);\n",
        "    let e = if i > 2 { step(d) } else { d };\n",
        "    print(e.count, \":\", e.limit);\n",
        "}\n",
    );
    let input = write_source(&dir, "flow.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "M2 should build: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "13\n10\n5:2\n6:2\n");

    // An early `return` of a record writes through the caller's destination
    // and skips the rest of the function body.
    let early = concat!(
        "record Vec2 { x: Int, y: Int }\n",
        "fn abs_vec(v: Vec2) -> Vec2 {\n",
        "    if v.x < 0 {\n",
        "        return Vec2(x: -v.x, y: v.y);\n",
        "    }\n",
        "    v\n",
        "}\n",
        "fn main() {\n",
        "    let a = abs_vec(Vec2(x: -4, y: 9));\n",
        "    let b = abs_vec(Vec2(x: 3, y: 8));\n",
        "    print(a.x, \":\", a.y);\n",
        "    print(b.x, \":\", b.y);\n",
        "}\n",
    );
    let early_input = write_source(&dir, "early.rf", early);
    let early_built = reef(
        &dir,
        &["build", &early_input, "--edition=m2", "-o", "early"],
    );
    assert_eq!(
        early_built.status,
        0,
        "M2 should build: {}",
        early_built.err()
    );
    let early_run = run_program(&dir.join("early"));
    assert_ran(&early_run, 0, "4:9\n3:8\n");
}

// M2 step 05, RFC 0006 REQ-006: a trap in a field initializer stops
// evaluation immediately; field initializers before it have already run
// once and later ones never run.
#[test]
fn m2_record_traps_stop_field_evaluation_in_order() {
    require_linux!();
    let dir = TempDir::new("m2-record-trap");
    let source = concat!(
        "record Triple { a: Int, b: Int, c: Int }\n",
        "fn field(tag: Int) -> Int {\n",
        "    print(\"f\", tag);\n",
        "    tag\n",
        "}\n",
        "fn main() {\n",
        "    let zero: Int = 0;\n",
        "    let t = Triple(a: field(1), b: 10 / zero, c: field(3));\n",
        "    print(t.b);\n",
        "}\n",
    );
    let input = write_source(&dir, "triple_trap.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "M2 should build: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_trapped(
        &run,
        "f1\n",
        "error: runtime trap: division by zero at triple_trap.rf:8:39\n",
    );
}

// M2 step 06: closed variants with scalar and record payloads, Option<T>,
// nested matches and Int/Bool matches execute natively through AOT, evaluating
// the scrutinee exactly once and selecting only the matching arm. Adding a
// case rejects the stale exhaustive client with E1124 naming the new case.
#[test]
fn m2_closed_sums_and_exhaustive_match_through_aot() {
    require_linux!();
    let dir = TempDir::new("m2-sums-aot");
    let source = concat!(
        "record Pair { a: Int, b: Int }\n",
        "variant Reply { Count(Int), Empty, Both(Pair), }\n",
        "fn scrut() -> Reply {\n",
        "    print(\"scrut\");\n",
        "    Reply::Both(Pair(a: 6, b: 7))\n",
        "}\n",
        "fn describe(r: Reply) -> Int {\n",
        "    match r {\n",
        "        Reply::Count(n) => { n * 2 },\n",
        "        Reply::Empty => { 0 },\n",
        "        Reply::Both(p) => { p.a + p.b },\n",
        "    }\n",
        "}\n",
        "fn unwrap_or(opt: Option<Int>, fallback: Int) -> Int {\n",
        "    match opt {\n",
        "        Option::Some(v) => { v },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn sign(n: Int) -> Int {\n",
        "    match n {\n",
        "        -5 => { 50 },\n",
        "        0 => { 100 },\n",
        "        _ => { match 3 > 2 { true => { 200 }, false => { 300 } } },\n",
        "    }\n",
        "}\n",
        "fn opt_pair(flag: Bool) -> Option<Pair> {\n",
        "    if flag { Option::Some(Pair(a: 10, b: 20)) } else { Option::None }\n",
        "}\n",
        "fn main() {\n",
        "    print(describe(Reply::Count(21)));\n",
        "    print(describe(Reply::Empty));\n",
        "    print(describe(scrut()));\n",
        "    print(unwrap_or(Option::Some(9), 4));\n",
        "    print(unwrap_or(Option::None, 4));\n",
        "    print(sign(-5), \",\", sign(0), \",\", sign(99));\n",
        "    let a = opt_pair(true);\n",
        "    let b = opt_pair(false);\n",
        "    print(match a { Option::Some(p) => { p.b }, Option::None => { 0 } });\n",
        "    print(match b { Option::Some(p) => { p.b }, Option::None => { 0 } });\n",
        "}\n",
    );
    let input = write_source(&dir, "sums.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "M2 sums AOT build failed: {}", built.err());
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "42\n0\nscrut\n13\n9\n4\n50,100,200\n20\n0\n");

    // Stale client: add a case `Added` to Reply and rebuild without changing
    // `describe` — the build fails at `match` with E1124 naming `Added`, and
    // does not overwrite the previous executable.
    let added = source.replace(
        "variant Reply { Count(Int), Empty, Both(Pair), }",
        "variant Reply { Count(Int), Empty, Both(Pair), Added }",
    );
    assert_ne!(added, source);
    write_source(&dir, "sums.rf", &added);
    let stale = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(stale.status, 1);
    assert!(stale.err().contains("error[E1124]"), "{}", stale.err());
    assert!(stale.err().contains("`Added`"), "{}", stale.err());
    assert!(
        stale.err().starts_with(&format!("{}:{}:5:", input, 8)),
        "{}",
        stale.err()
    );
    // The old executable still runs and prints its original output.
    let again = run_program(&dir.join("prog"));
    assert_ran(&again, 0, "42\n0\nscrut\n13\n9\n4\n50,100,200\n20\n0\n");

    // M1 control: the same source is rejected under M1 at its first `.`
    // (`.` is not a token character in the M1 lexer, before parsing).
    let m1 = reef(&dir, &["build", &input, "-o", "m1_prog"]);
    assert_eq!(m1.status, 1);
    assert!(m1.err().contains("error[E0101]"), "{}", m1.err());
}

// M2 step 06: payload bindings are scoped to their arm (not visible after
// match or in sibling arms), and non-continuing arms (`return`) take no part
// in the join type.
#[test]
fn m2_match_scope_and_diverging_arms_through_aot() {
    require_linux!();
    let dir = TempDir::new("m2-sums-scope");
    let source = concat!(
        "variant Outcome { Value(Int), Failed }\n",
        "fn run(flag: Bool) -> Int {\n",
        "    let r = if flag { Outcome::Value(17) } else { Outcome::Failed };\n",
        "    match r {\n",
        "        Outcome::Value(v) => { return v; },\n",
        "        Outcome::Failed => { print(\"failed\"); },\n",
        "    }\n",
        "    99\n",
        "}\n",
        "fn main() {\n",
        "    print(run(true));\n",
        "    print(run(false));\n",
        "}\n",
    );
    let input = write_source(&dir, "scope.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M2 match scope build failed: {}",
        built.err()
    );
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "17\nfailed\n99\n");

    // A payload name is not visible outside its arm -> E1001.
    let leak = "variant V { A(Int), B }\nfn main() { let v = V::A(1); match v { V::A(x) => { print(x); }, V::B => { print(0); } } print(x); }\n";
    let leak_input = write_source(&dir, "leak.rf", leak);
    let m2 = reef(
        &dir,
        &["build", &leak_input, "--edition=m2", "-o", "leak_prog"],
    );
    assert_eq!(m2.status, 1);
    assert!(m2.err().contains("error[E1001]"), "{}", m2.err());
}

// Correctness regression: aggregate call arguments, record fields and
// `Variant::Case` payloads take their value copy at the moment they are
// evaluated (RFC 0006 value semantics, REQ-007), so a later argument, field
// or arm statement that mutates the source binding cannot change the
// value already passed or bound. A match payload binding is likewise an
// independent immutable local value, not an alias into the scrutinee slot.
#[test]
fn m2_aggregate_values_snapshot_before_later_effects() {
    require_linux!();
    let dir = TempDir::new("m2-value-snapshot");
    let source = concat!(
        "record Point { x: Int }\n",
        "record Boxed { p: Point }\n",
        "record PairP { a: Point, second: Int }\n",
        "variant Holder { Wrap(Point), Empty }\n",
        "fn first(p: Point, ignored: Int) -> Int { p.x }\n",
        "fn first_boxed(b: Boxed, ignored: Int) -> Int { b.p.x }\n",
        "fn pick_holder(h: Holder, ignored: Int) -> Int {\n",
        "    match h {\n",
        "        Holder::Wrap(p) => { p.x },\n",
        "        Holder::Empty => { -1 },\n",
        "    }\n",
        "}\n",
        "fn arm_local_copy() -> Int {\n",
        "    let mut w = Holder::Wrap(Point(x: 3));\n",
        "    match w {\n",
        "        Holder::Wrap(p) => {\n",
        "            w = Holder::Wrap(Point(x: 77));\n",
        "            p.x\n",
        "        },\n",
        "        Holder::Empty => { 0 },\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let mut p = Point(x: 1);\n",
        "    print(first(p, { p = Point(x: 9); 0 }));\n",
        "    let mut b = Boxed(p: Point(x: 5));\n",
        "    print(first_boxed(b, { b = Boxed(p: Point(x: 11)); 0 }));\n",
        "    let mut h = Holder::Wrap(Point(x: 4));\n",
        "    print(pick_holder(h, { h = Holder::Wrap(Point(x: 8)); 0 }));\n",
        "    let mut q = Point(x: 2);\n",
        "    let built = PairP(a: q, second: { q = Point(x: 6); 0 });\n",
        "    print(built.a.x);\n",
        "    print(arm_local_copy());\n",
        "}\n",
    );
    let input = write_source(&dir, "snapshot.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "1\n5\n4\n2\n3\n");
}

// Correctness regression: a `print` nested inside another `print`'s argument
// evaluation must not overwrite the outer `print`'s already-evaluated
// arguments. Sequential (non-overlapping) print sites still share storage.
#[test]
fn m2_nested_prints_do_not_clobber_outer_arguments() {
    require_linux!();
    let dir = TempDir::new("m2-nested-print");
    let source = concat!(
        "fn main() {\n",
        "    print(1, { print(9); 2 });\n",
        "    print(10, { print(20, 21); 30 }, { print(40); 50 });\n",
        "    print(1, { print(2, { print(3); 4 }); 5 });\n",
        "    print(true, { print(false); true });\n",
        "}\n",
    );
    let input = write_source(&dir, "nested_print.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(
        &run,
        0,
        "9\n12\n2021\n40\n103050\n3\n24\n15\nfalse\ntruetrue\n",
    );
}

// P1-05 regression: M1 allows ordinary functions named `Option` and `Result`
// and compiles and executes them to native code.
#[test]
fn m1_functions_named_option_and_result_build_and_run() {
    require_linux!();
    let dir = TempDir::new("m1-option-result-fn");
    let source = "fn Option() -> Int { 42 }\nfn Result() -> Int { Option() + 1 }\nfn main() { print(Result()); }\n";
    let input = write_source(&dir, "builtin_names.rf", source);
    let built = reef(&dir, &["build", &input, "-o", "prog"]);
    assert_eq!(
        built.status,
        0,
        "M1 must accept fn Option/Result: {}",
        built.err()
    );
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "43\n");
}

// P1-03 regression: a program where `return if ... { break; }` can leave a
// non-unit function without a return value must fail to build and leave no
// executable behind.
#[test]
fn m2_break_in_return_operand_is_rejected_and_produces_no_binary() {
    require_linux!();
    let dir = TempDir::new("m2-return-break-reject");
    let source = concat!(
        "fn f(stop: Bool) -> Int {\n",
        "    loop {\n",
        "        return if stop { break; } else { 7 };\n",
        "    }\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    let input = write_source(&dir, "ret_break.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(
        built.status,
        1,
        "expected E1107 rejection, stderr: {}",
        built.err()
    );
    assert!(built.err().contains("error[E1107]"), "{}", built.err());
    assert!(!dir.join("prog").exists());
}

// Step 08 (M2 typed failure): Result<T, E>, Result::Ok / Result::Err, exhaustive
// match on Result, and postfix `?` propagation compile and run natively.
#[test]
fn m2_result_and_question_mark_through_aot() {
    require_linux!();
    let dir = TempDir::new("m2-result-aot");
    let source = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn parse(ok: Bool) -> Result<Int, ParseError> {\n",
        "    if ok { Result::Ok(6) } else { Result::Err(ParseError::OutOfRange) }\n",
        "}\n",
        "fn double_it(b: Bool) -> Result<Int, ParseError> {\n",
        "    let v = parse(b)?;\n",
        "    if v > 10 { return Result::Err(ParseError::InvalidDigit); }\n",
        "    Result::Ok(v * 2)\n",
        "}\n",
        "fn quad_it(b: Bool) -> Result<Int, ParseError> {\n",
        "    let a = double_it(b)?;\n",
        "    let c = double_it(a > 5)?;\n",
        "    Result::Ok(c * 2)\n",
        "}\n",
        "fn main() {\n",
        "    match quad_it(true) {\n",
        "        Result::Ok(n) => { print(\"ok:\", n); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { print(\"err:InvalidDigit\"); },\n",
        "                ParseError::OutOfRange => { print(\"err:OutOfRange\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "    match double_it(false) {\n",
        "        Result::Ok(n) => { print(\"unexpected\", n); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { print(\"Err(InvalidDigit)\"); },\n",
        "                ParseError::OutOfRange => { print(\"Err(OutOfRange)\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "    match quad_it(false) {\n",
        "        Result::Ok(n) => { print(n); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::OutOfRange => { print(\"propagated OutOfRange\"); },\n",
        "                ParseError::InvalidDigit => { print(\"propagated InvalidDigit\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "}\n",
    );
    let input = write_source(&dir, "result.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "ok:24\nErr(OutOfRange)\npropagated OutOfRange\n");
}

#[test]
fn m2_question_mark_propagates_errors_with_exact_order_and_leaves_no_partial_output() {
    require_linux!();
    let dir = TempDir::new("m2-question-order");
    let source = concat!(
        "variant StepError { FirstFailed, SecondFailed }\n",
        "fn step1(ok: Bool) -> Result<Int, StepError> {\n",
        "    print(\"step1\");\n",
        "    if ok { Result::Ok(10) } else { Result::Err(StepError::FirstFailed) }\n",
        "}\n",
        "fn step2(ok: Bool) -> Result<Int, StepError> {\n",
        "    print(\"step2\");\n",
        "    if ok { Result::Ok(3) } else { Result::Err(StepError::SecondFailed) }\n",
        "}\n",
        "fn combine(a: Bool, b: Bool) -> Result<Int, StepError> {\n",
        "    let x = step1(a)?;\n",
        "    let y = step2(b)?;\n",
        "    Result::Ok(x + y)\n",
        "}\n",
        "fn report(a: Bool, b: Bool) {\n",
        "    match combine(a, b) {\n",
        "        Result::Ok(n) => { print(\"=\", n); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                StepError::FirstFailed => { print(\"E1\"); },\n",
        "                StepError::SecondFailed => { print(\"E2\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    report(true, true);\n",
        "    report(false, true);\n",
        "    report(true, false);\n",
        "}\n",
    );
    let input = write_source(&dir, "order.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "step1\nstep2\n=13\nstep1\nE1\nstep1\nstep2\nE2\n");
}

#[test]
fn m2_error_translation_uses_explicit_match() {
    require_linux!();
    let dir = TempDir::new("m2-err-translate");
    let source = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant LowErr { Small }\n",
        "variant HighErr { Overflow, Missing }\n",
        "fn low(ok: Bool) -> Result<Point, LowErr> {\n",
        "    if ok { Result::Ok(Point(x: 3, y: 4)) } else { Result::Err(LowErr::Small) }\n",
        "}\n",
        "fn high(ok: Bool) -> Result<Int, HighErr> {\n",
        "    let p = match low(ok) {\n",
        "        Result::Ok(v) => { v },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                LowErr::Small => { return Result::Err(HighErr::Missing); },\n",
        "            }\n",
        "        },\n",
        "    };\n",
        "    if p.x + p.y > 10 { Result::Err(HighErr::Overflow) } else { Result::Ok(p.x + p.y) }\n",
        "}\n",
        "fn show(ok: Bool) {\n",
        "    match high(ok) {\n",
        "        Result::Ok(n) => { print(\"Ok(\", n, \")\"); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                HighErr::Overflow => { print(\"Err(Overflow)\"); },\n",
        "                HighErr::Missing => { print(\"Err(Missing)\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "}\n",
        "fn main() { show(true); show(false); }\n",
    );
    let input = write_source(&dir, "translate.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("prog"));
    assert_ran(&run, 0, "Ok(7)\nErr(Missing)\n");
}

// Step 10 (bounded `Copy` functions): generic `choose<T: Copy>` matches its two
// concrete hand-written counterparts on the same calls, monomorphizes records
// and Bool/Int scalars, and runs natively under --edition=m2.
#[test]
fn m2_bounded_choose_matches_concrete_functions_through_aot() {
    require_linux!();
    let dir = TempDir::new("m2-bounded-choose-aot");
    let source = concat!(
        "record Pair { left: Int, right: Int }\n",
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn choose_int(left: Int, right: Int, first: Bool) -> Int {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn choose_bool(left: Bool, right: Bool, first: Bool) -> Bool {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn unused<T: Copy>(x: T) -> T { x }\n",
        "fn show(flag: Bool) {\n",
        "    let g = choose(11, 22, flag);\n",
        "    let c = choose_int(11, 22, flag);\n",
        "    if g == c { print(\"same-int:\", g); } else { print(\"DIFF\"); }\n",
        "    let gb = choose(true, false, flag);\n",
        "    let cb = choose_bool(true, false, flag);\n",
        "    if gb == cb { print(\"same-bool:\", gb); } else { print(\"DIFF-B\"); }\n",
        "}\n",
        "fn main() {\n",
        "    show(true);\n",
        "    show(false);\n",
        "    let p = choose(Pair(left: 7, right: 8), Pair(left: 9, right: 10), false);\n",
        "    print(p.left, p.right);\n",
        "}\n",
    );
    let input = write_source(&dir, "bounded.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "prog"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    assert_eq!(built.err(), "");
    let run = run_program(&dir.join("prog"));
    assert_ran(
        &run,
        0,
        "same-int:11\nsame-bool:true\nsame-int:22\nsame-bool:false\n910\n",
    );

    // M1 rejects generic function syntax unchanged.
    let m1_input = write_source(
        &dir,
        "bounded_m1.rf",
        "fn choose<T: Copy>(left: T, right: T) -> T { left }\nfn main() { choose(1, 2); }\n",
    );
    let m1 = reef(&dir, &["build", &m1_input, "--edition=m1", "-o", "m1.out"]);
    assert_eq!(m1.status, 1, "M1 must reject generic syntax");
    assert!(m1.err().contains("error[E0201]"), "{}", m1.err());
}

#[test]
fn m2_diverging_tail_if_match_and_blocks_execute_branches_without_trap() {
    require_linux!();
    let dir = TempDir::new("m2-diverging-tail-aot");
    let source = concat!(
        "record Pair { x: Int, y: Int }\n",
        "variant Pick { A, B }\n",
        "fn pick_if(b: Bool) -> Int {\n",
        "    if b { return 11; } else { return 22; }\n",
        "}\n",
        "fn pick_match(k: Pick) -> Int {\n",
        "    match k { Pick::A => { return 31; }, Pick::B => { return 32; } }\n",
        "}\n",
        "fn pick_block(b: Bool) -> Int {\n",
        "    { if b { return 41; } else { return 42; } }\n",
        "}\n",
        "fn pick_record(b: Bool) -> Pair {\n",
        "    if b { return Pair(x: 1, y: 2); } else { return Pair(x: 3, y: 4); }\n",
        "}\n",
        "fn pick_pair_tail(b: Bool) -> Pair {\n",
        "    match b { true => { return Pair(x: 5, y: 6); }, false => { return Pair(x: 7, y: 8); } }\n",
        "}\n",
        "fn main() {\n",
        "    print(pick_if(true), pick_if(false));\n",
        "    print(pick_match(Pick::A), pick_match(Pick::B));\n",
        "    print(pick_block(true), pick_block(false));\n",
        "    let p = pick_record(false);\n",
        "    print(p.x, p.y);\n",
        "    let q = pick_pair_tail(true);\n",
        "    print(q.x, q.y);\n",
        "}\n",
    );
    let input = write_source(&dir, "diverge.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "diverge"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("diverge"));
    assert_ran(&run, 0, "1122\n3132\n4142\n34\n56\n");
}

#[test]
fn m2_diverging_match_scrutinee_builds_and_runs_without_trap() {
    require_linux!();
    let dir = TempDir::new("m2-diverging-match-scrutinee-aot");
    let source = concat!(
        "record Box { v: Int }\n",
        "fn scalar() -> Int {\n",
        "    let x = match ({ return 7; }) { _ => { 1 } };\n",
        "    return x;\n",
        "}\n",
        "fn aggregate() -> Int {\n",
        "    let b = match ({ return 9; }) { _ => { Box(v: 3) } };\n",
        "    return b.v;\n",
        "}\n",
        "fn statement() -> Int {\n",
        "    match ({ return 5; }) { _ => {} }\n",
        "    return 0;\n",
        "}\n",
        "fn loop_break() -> Int {\n",
        "    let mut n = 0;\n",
        "    loop {\n",
        "        let x = match ({ n = n + 1; break; }) { _ => { 1 } };\n",
        "        n = x;\n",
        "    }\n",
        "    return n;\n",
        "}\n",
        "fn main() {\n",
        "    print(scalar());\n",
        "    print(aggregate());\n",
        "    print(statement());\n",
        "    print(loop_break());\n",
        "}\n",
    );
    let input = write_source(&dir, "div_match.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "div_match"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program_with_timeout(&dir.join("div_match"), std::time::Duration::from_secs(5))
        .expect("program must terminate within 5s");
    assert_ran(&run, 0, "7\n9\n5\n1\n");
}

#[test]
fn m2_short_circuit_break_after_loop_reaches_missing_return_check() {
    require_linux!();
    let dir = TempDir::new("m2-sc-break-aot");
    // Reviewer counterexample: when stop is true, `loop` breaks and falls
    // out of `f` without a return value -> E1107, never an accepted build.
    let src = concat!(
        "fn f(stop: Bool) -> Bool {\n",
        "    loop {\n",
        "        return (if stop { break; } else { true }) && true;\n",
        "    }\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    let input = write_source(&dir, "sc_break.rf", src);
    let run = reef(&dir, &["build", &input, "--edition=m2", "-o", "sc_break"]);
    assert_eq!(run.status, 1, "expected E1107 rejection: {:?}", run.out());
    assert!(run.err().contains("error[E1107]"), "{}", run.err());

    // Positive runtime control: the reachable `break` path is actually reached
    // through a short-circuit operand at run time, exits the `loop`, and lets
    // the function return a proper value afterwards.
    let ok_clean = concat!(
        "fn f(stop: Bool) -> Bool {\n",
        "    let mut ticks = 0;\n",
        "    loop {\n",
        "        ticks = ticks + 1;\n",
        "        let x = (if stop { true } else { false }) || (if ticks >= 2 { true } else { false });\n",
        "        if x { break; }\n",
        "    }\n",
        "    return true;\n",
        "}\n",
        "fn main() { print(f(true)); print(f(false)); }\n",
    );
    // And an operand-embedded `break` (the exact shape checked in flow.rs)
    // inside an outer value-returning block statement after the loop:
    let embedded = concat!(
        "fn f(stop: Bool) -> Int {\n",
        "    loop {\n",
        "        let y = (if stop { break; } else { false }) || false;\n",
        "        print(y);\n",
        "    }\n",
        "    return 7;\n",
        "}\n",
        "fn main() {\n",
        "    print(f(true));\n",
        "}\n",
    );
    for (name, body, want) in [
        ("sc_break_ok.rf", ok_clean, "true\ntrue\n"),
        ("sc_break_emb.rf", embedded, "7\n"),
    ] {
        let ok_input = write_source(&dir, name, body);
        let exe = name.trim_end_matches(".rf");
        let ok_built = reef(&dir, &["build", &ok_input, "--edition=m2", "-o", exe]);
        assert_eq!(
            ok_built.status,
            0,
            "valid control {name} build failed: {}",
            ok_built.err()
        );
        let ok_run = run_program_with_timeout(&dir.join(exe), std::time::Duration::from_secs(5))
            .expect("positive control must terminate within 5s");
        assert_ran(&ok_run, 0, want);
    }
}

// Zeroing of inactive `Result` payload bytes on `?` failure propagation is
// checked at the backend unit level by inspecting emitted instructions and
// by constructing a `Result<Big, Err>` return slot pre-filled with nonzero
// sentinel bytes and checking every byte after propagation.

#[test]
fn m2_generic_match_bindings_and_none_inference_execute_natively() {
    require_linux!();
    let dir = TempDir::new("m2-gen-match-bindings-aot");
    let src = concat!(
        "variant V { A(Int), B }\n",
        "variant E { Bad(Int) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn first_or<T: Copy>(value: Option<T>, fallback: T) -> T {\n",
        "    match value { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn get(ok: Bool) -> Result<Int, E> {\n",
        "    if ok { Result::Ok(5) } else { Result::Err(E::Bad(8)) }\n",
        "}\n",
        "fn main() {\n",
        "    match V::A(7) {\n",
        "        V::A(x) => { print(id(x)); },\n",
        "        V::B => { print(0); },\n",
        "    }\n",
        "    match get(false) {\n",
        "        Result::Ok(value) => { print(id(value)); },\n",
        "        Result::Err(err) => { match err { E::Bad(n) => { print(id(n)); } } },\n",
        "    }\n",
        "    print(first_or(Option::None, 42));\n",
        "    print(first_or(Option::Some(17), 42));\n",
        "}\n",
    );
    let input = write_source(&dir, "gen_match.rf", src);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "gen_match"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program(&dir.join("gen_match"));
    assert_ran(&run, 0, "7\n8\n42\n17\n");
}

#[test]
fn m2_internal_generic_instance_names_are_rejected_with_e1002_in_aot_cli() {
    require_linux!();
    let dir = TempDir::new("m2-gen-hygiene-aot");
    for (idx, src) in [
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id(1)); print(id__mono_0(9)); }\n",
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id__mono_0(9)); }\n",
    ]
    .iter()
    .enumerate()
    {
        let name = format!("hyg_{idx}.rf");
        let input = write_source(&dir, &name, src);
        let exe = format!("hyg_{idx}");
        let run = reef(&dir, &["build", &input, "--edition=m2", "-o", &exe]);
        assert_eq!(run.status, 1, "case {idx} must be rejected");
        assert!(
            run.err().contains("error[E1002]"),
            "case {idx}: {}",
            run.err()
        );
    }
}

#[test]
fn m2_symbolic_generic_bounds_execute_natively_and_reject_invalid_templates() {
    require_linux!();
    let dir = TempDir::new("m2-symbolic-generic-bounds-aot");
    let ok_src = concat!(
        "fn pick<T: Copy>(o: Option<T>, d: T) -> T {\n",
        "    match o { Option::Some(x) => { let y: T = x; y }, Option::None => { d } }\n",
        "}\n",
        "fn choose<T: Copy>(x: T, b: Bool) -> T { if b { x } else { x } }\n",
        "fn main() {\n",
        "    print(pick(Option::Some(7), 0));\n",
        "    print(pick(Option::None, 11));\n",
        "    print(choose(5, true));\n",
        "}\n",
    );
    let input = write_source(&dir, "sym_ok.rf", ok_src);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "sym_ok"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program_with_timeout(&dir.join("sym_ok"), std::time::Duration::from_secs(5))
        .expect("sym_ok must terminate within 5s");
    assert_ran(&run, 0, "7\n11\n5\n");

    let bad_src = "fn f<T: Copy>(x: T, b: Bool) -> T { if b { x } else { 0 } }\nfn main() { print(f(true, true)); }\n";
    let bad_input = write_source(&dir, "sym_bad.rf", bad_src);
    let bad_built = reef(
        &dir,
        &["build", &bad_input, "--edition=m2", "-o", "sym_bad"],
    );
    assert_eq!(bad_built.status, 1, "branch divergence must fail");
    assert!(
        bad_built.err().contains("error[E1137]"),
        "{}",
        bad_built.err()
    );
}

// P1 cross-feature machine-code differential: templates combined with Option,
// Result + `?`, match, value blocks, short-circuit side effects and nested
// Option instantiations must produce byte-for-byte identical native output to
// hand-written concrete functions with the same evaluation order.
#[test]
fn m2_cross_feature_generic_templates_match_concrete_aot() {
    require_linux!();
    let dir = TempDir::new("m2-cross-generic-aot");
    let source = concat!(
        "record Pair { left: Int, right: Int }\n",
        "variant Fail { Code(Int), Empty }\n",
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn choose_int(left: Int, right: Int, first: Bool) -> Int {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn first_or<T: Copy>(value: Option<T>, fallback: T) -> T {\n",
        "    match value { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn first_or_int(value: Option<Int>, fallback: Int) -> Int {\n",
        "    match value { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn wrap<T: Copy>(value: T) -> Option<T> { Option::Some(value) }\n",
        "fn wrap_int(value: Int) -> Option<Int> { Option::Some(value) }\n",
        "fn wrap_int_twice(value: Int) -> Option<Option<Int>> { Option::Some(Option::Some(value)) }\n",
        "fn compose<T: Copy>(outer: Option<Option<T>>, inner_fallback: T, fallback: T) -> T {\n",
        "    match outer {\n",
        "        Option::Some(inner) => { first_or(inner, inner_fallback) },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn compose_int(outer: Option<Option<Int>>, inner_fallback: Int, fallback: Int) -> Int {\n",
        "    match outer {\n",
        "        Option::Some(inner) => { first_or_int(inner, inner_fallback) },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn score(p: Pair, bias: Int) -> Int { p.left * 10 + p.right + bias }\n",
        "fn score_int(p: Pair, bias: Int) -> Int { p.left * 10 + p.right + bias }\n",
        "fn pair_identity<T: Copy>(p: Pair, v: T) -> Pair { p }\n",
        "fn pair_int(p: Pair, v: Int) -> Pair { p }\n",
        "fn side(v: Int) -> Int { print(v); v }\n",
        "fn maybe(ok: Bool) -> Result<Int, Fail> {\n",
        "    if ok { Result::Ok(7) } else { Result::Err(Fail::Code(9)) }\n",
        "}\n",
        "fn chain(ok: Bool) -> Result<Int, Fail> {\n",
        "    let a = maybe(ok)?;\n",
        "    let b = maybe(!ok)?;\n",
        "    Result::Ok(choose(a, b, ok))\n",
        "}\n",
        "fn chain_ok() -> Result<Int, Fail> {\n",
        "    let a = maybe(true)?;\n",
        "    let b = maybe(true)?;\n",
        "    Result::Ok(choose(a, b, a < b))\n",
        "}\n",
        "fn chain_plain(ok: Bool) -> Result<Int, Fail> {\n",
        "    let a = match maybe(ok) { Result::Ok(v) => { v }, Result::Err(e) => { return Result::Err(e); } };\n",
        "    let b = match maybe(!ok) { Result::Ok(v) => { v }, Result::Err(e) => { return Result::Err(e); } };\n",
        "    Result::Ok(choose_int(a, b, ok))\n",
        "}\n",
        "fn show_code(tag: Int, v: Int) { print(tag); print(v); }\n",
        "fn main() {\n",
        "    match chain(true) { Result::Ok(v) => { show_code(1, v); }, Result::Err(e) => { match e { Fail::Code(n) => { show_code(2, n); }, Fail::Empty => { print(3); } } } }\n",
        "    match chain_plain(true) { Result::Ok(v) => { show_code(1, v); }, Result::Err(e) => { match e { Fail::Code(n) => { show_code(2, n); }, Fail::Empty => { print(3); } } } }\n",
        "    match chain(false) { Result::Ok(v) => { show_code(1, v); }, Result::Err(e) => { match e { Fail::Code(n) => { show_code(2, n); }, Fail::Empty => { print(3); } } } }\n",
        "    match chain_plain(false) { Result::Ok(v) => { show_code(1, v); }, Result::Err(e) => { match e { Fail::Code(n) => { show_code(2, n); }, Fail::Empty => { print(3); } } } }\n",
        "    match chain_ok() { Result::Ok(v) => { show_code(1, v); }, Result::Err(e) => { match e { Fail::Code(n) => { show_code(2, n); }, Fail::Empty => { print(3); } } } }\n",
        "    main_tail();\n",
        "}\n",
        "fn main_tail() {\n",
        "    print(compose(wrap(wrap(3)), 11, 13));\n",
        "    print(compose_int(wrap_int_twice(3), 11, 13));\n",
        "    let inner_none: Option<Int> = Option::None;\n",
        "    print(compose(Option::Some(inner_none), 11, 13));\n",
        "    print(compose_int(Option::Some(inner_none), 11, 13));\n",
        "    print(compose(Option::None, 11, 13));\n",
        "    print(compose_int(Option::None, 11, 13));\n",
        "    let a = choose(Pair(left: 2, right: 3), Pair(left: 4, right: 5), true);\n",
        "    let b = choose(Pair(left: 2, right: 3), Pair(left: 4, right: 5), false);\n",
        "    print(score(pair_identity(a, side(99)), 1));\n",
        "    print(score(pair_identity(b, side(98)), 2));\n",
        "    print(score_int(a, 1));\n",
        "    print(score_int(b, 2));\n",
        "    print(choose(side(1), side(2), side(0) == 0));\n",
        "    print(choose_int(side(1), side(2), side(0) == 0));\n",
        "}\n",
    );
    let input = write_source(&dir, "cross_gen.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "cross_gen"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program_with_timeout(&dir.join("cross_gen"), std::time::Duration::from_secs(5))
        .expect("cross_gen must terminate within 5s");
    assert_ran(
        &run,
        0,
        concat!(
            "2\n9\n2\n9\n2\n9\n2\n9\n",
            "1\n7\n",
            "3\n3\n11\n11\n13\n13\n",
            "99\n24\n98\n47\n24\n47\n",
            "1\n2\n0\n1\n",
            "1\n2\n0\n1\n"
        ),
    );
}

// Nested `Option<T>` substitution where `T` itself is `Option<Int>`: a
// template with `-> Option<T>` returning bare `Option::None` in an untyped
// else-branch must instantiate and execute with the right runtime tags.
#[test]
fn m2_nested_option_substitution_executes_natively() {
    require_linux!();
    let dir = TempDir::new("m2-nested-opt-aot");
    let source = concat!(
        "fn outer_or_none<T: Copy>(b: Bool, o: Option<T>) -> Option<T> {\n",
        "    if b { o } else { Option::None }\n",
        "}\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn show_nested(o: Option<Option<Int>>) {\n",
        "    match o {\n",
        "        Option::None => { print(\"outer-none\"); },\n",
        "        Option::Some(inner) => {\n",
        "            match inner {\n",
        "                Option::None => { print(\"inner-none\"); },\n",
        "                Option::Some(v) => { print(\"value\"); print(v); }\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let a: Option<Option<Int>> = outer_or_none(true, Option::Some(Option::Some(41)));\n",
        "    let b: Option<Option<Int>> = outer_or_none(false, Option::Some(Option::Some(42)));\n",
        "    let inner_none: Option<Int> = Option::None;\n",
        "    let c: Option<Option<Int>> = outer_or_none(true, Option::Some(inner_none));\n",
        "    let d: Option<Option<Int>> = id(a);\n",
        "    show_nested(a);\n",
        "    show_nested(b);\n",
        "    show_nested(c);\n",
        "    show_nested(d);\n",
        "}\n",
    );
    let input = write_source(&dir, "nested_opt.rf", source);
    let built = reef(&dir, &["build", &input, "--edition=m2", "-o", "nested_opt"]);
    assert_eq!(built.status, 0, "build failed: {}", built.err());
    let run = run_program_with_timeout(&dir.join("nested_opt"), std::time::Duration::from_secs(5))
        .expect("nested_opt must terminate within 5s");
    assert_ran(&run, 0, "value\n41\nouter-none\ninner-none\nvalue\n41\n");
}
