//! Cross-feature native AOT differential tests (batch 29):
//! short-circuit control flow inside `T: Copy` templates guarding real machine
//! division/modulo by zero (`go && (10 / n > 1)` with `n = 0` and `go = false`,
//! `skip || (10 % n == 0)` with `n = 0` and `skip = true`), and loop-carried
//! modulo guards combined with `Option<Int>` early return. If monomorphized
//! short-circuit edges were broken or traps hoisted, the native executable
//! would trap instead of printing the expected scalar output.

#[path = "support/mod.rs"]
mod support;

use std::fs;
use std::time::Duration;

use support::*;

fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

macro_rules! require_linux {
    () => {
        if !supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

fn build_and_run(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let file_name = format!("{tag}.rf");
    let input = dir.join(&file_name);
    fs::write(&input, source).expect("write source");
    let built = reef(
        &dir,
        &[
            "build",
            input.to_str().expect("utf8 path"),
            "--edition=m2",
            "-o",
            tag,
        ],
    );
    assert_eq!(built.status, 0, "{tag} build failed:\n{}", built.err());
    run_program_with_timeout(&dir.join(tag), Duration::from_secs(5))
        .unwrap_or_else(|| panic!("{tag} did not terminate within 5s"))
}

fn assert_generic_matches_manual(tag: &str, generic: &str, manual: &str, expected: &str) {
    let g = build_and_run(&format!("{tag}_g"), generic);
    let m = build_and_run(&format!("{tag}_m"), manual);
    assert_eq!(g.status, 0, "{tag} generic exited nonzero: {}", g.err());
    assert_eq!(m.status, 0, "{tag} manual exited nonzero: {}", m.err());
    assert_eq!(
        (g.status, g.out(), g.err()),
        (m.status, m.out(), m.err()),
        "{tag}: generic and handwritten specializations diverged"
    );
    assert_eq!(g.out(), expected, "{tag}: unexpected stdout");
    assert_eq!(g.err(), "", "{tag}: unexpected stderr");
}

#[test]
fn short_circuit_avoids_div_by_zero_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "sc_div0_29",
        concat!(
            "fn safe_div<T: Copy>(t: T, n: Int, go: Bool) -> Bool {\n",
            "    go && (10 / n > 1)\n",
            "}\n",
            "fn safe_or<T: Copy>(t: T, n: Int, skip: Bool) -> Bool {\n",
            "    skip || (10 % n == 0)\n",
            "}\n",
            "fn guard_int<T: Copy>(t: T, n: Int) -> Int {\n",
            "    if n == 0 { 0 } else { 100 / n }\n",
            "}\n",
            "fn main() {\n",
            "    print(safe_div(1, 0, false));\n",
            "    print(safe_div(2, 2, true));\n",
            "    print(safe_or(true, 0, true));\n",
            "    print(safe_or(false, 3, false));\n",
            "    print(guard_int(7, 0));\n",
            "    print(guard_int(7, 4));\n",
            "}\n",
        ),
        concat!(
            "fn safe_div_i(t: Int, n: Int, go: Bool) -> Bool {\n",
            "    go && (10 / n > 1)\n",
            "}\n",
            "fn safe_div_b(t: Bool, n: Int, go: Bool) -> Bool {\n",
            "    go && (10 / n > 1)\n",
            "}\n",
            "fn safe_or_b(t: Bool, n: Int, skip: Bool) -> Bool {\n",
            "    skip || (10 % n == 0)\n",
            "}\n",
            "fn guard_int_i(t: Int, n: Int) -> Int {\n",
            "    if n == 0 { 0 } else { 100 / n }\n",
            "}\n",
            "fn main() {\n",
            "    print(safe_div_i(1, 0, false));\n",
            "    print(safe_div_i(2, 2, true));\n",
            "    print(safe_or_b(true, 0, true));\n",
            "    print(safe_or_b(false, 3, false));\n",
            "    print(guard_int_i(7, 0));\n",
            "    print(guard_int_i(7, 4));\n",
            "}\n",
        ),
        "false\ntrue\ntrue\nfalse\n0\n25\n",
    );
}

#[test]
fn loop_short_circuit_mod_guard_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "loop_sc_mod29",
        concat!(
            "fn loop_guard<T: Copy>(t: T, count: Int) -> Int {\n",
            "    let mut acc = 1;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        let keep = i % 2 == 0 || (acc % i == 0);\n",
            "        if keep {\n",
            "            acc = acc * i + (i / (i - i + 1));\n",
            "        }\n",
            "        if i == count {\n",
            "            let m = Option::Some(acc);\n",
            "            match m {\n",
            "                Option::Some(v) => { return v; },\n",
            "                Option::None => { return 0; },\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_guard(1, 4));\n",
            "    print(loop_guard(true, 7));\n",
            "}\n",
        ),
        concat!(
            "fn loop_guard_i(t: Int, count: Int) -> Int {\n",
            "    let mut acc = 1;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        let keep = i % 2 == 0 || (acc % i == 0);\n",
            "        if keep {\n",
            "            acc = acc * i + (i / (i - i + 1));\n",
            "        }\n",
            "        if i == count {\n",
            "            let m = Option::Some(acc);\n",
            "            match m {\n",
            "                Option::Some(v) => { return v; },\n",
            "                Option::None => { return 0; },\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn loop_guard_b(t: Bool, count: Int) -> Int {\n",
            "    let mut acc = 1;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        let keep = i % 2 == 0 || (acc % i == 0);\n",
            "        if keep {\n",
            "            acc = acc * i + (i / (i - i + 1));\n",
            "        }\n",
            "        if i == count {\n",
            "            let m = Option::Some(acc);\n",
            "            match m {\n",
            "                Option::Some(v) => { return v; },\n",
            "                Option::None => { return 0; },\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_guard_i(1, 4));\n",
            "    print(loop_guard_b(true, 7));\n",
            "}\n",
        ),
        "88\n534\n",
    );
}
