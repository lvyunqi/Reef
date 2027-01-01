//! Cross-feature native AOT differential tests (batch 32):
//! templates taking `T` and `Option<T>` arguments while returning concrete
//! records (`Pair`) and concrete `Result<Int, Code>` values, variant values
//! used as `T` across nested `Option` helpers in loops, and nested multi-
//! argument templates taking both `T` and `Option<T>` positions.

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
fn t_inputs_to_concrete_pair_and_result_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "t_in_res32",
        concat!(
            "record Pair { a: Int, b: Int }\n",
            "variant Code { Bad, Worse }\n",
            "fn truth<T: Copy>(t: T, b: Bool) -> Bool { let keep = t; b }\n",
            "fn measure<T: Copy>(t: T, seed: Int) -> Int { let keep = t; seed }\n",
            "fn pair_from<T: Copy>(t: T, a: Int, b: Int) -> Pair { let keep = t; Pair(a: a, b: b) }\n",
            "fn res_from<T: Copy>(t: T, ok: Bool, n: Int) -> Result<Int, Code> {\n",
            "    let keep = t;\n",
            "    if ok { Result::Ok(n) } else { Result::Err(Code::Bad) }\n",
            "}\n",
            "fn has_elem<T: Copy>(o: Option<T>) -> Bool {\n",
            "    match o { Option::Some(v) => { let k = v; true }, Option::None => { false } }\n",
            "}\n",
            "fn pipeline<T: Copy>(x: T, o: Option<T>, n: Int) -> Pair {\n",
            "    let g = truth(x, n > 1) && truth(x, has_elem(o));\n",
            "    let base = measure(x, n) + measure(x, 3);\n",
            "    let p: Pair = if g { pair_from(x, base, n) } else { pair_from(x, n, base) };\n",
            "    match res_from(x, g, p.a) {\n",
            "        Result::Ok(v) => { Pair(a: v, b: p.b) },\n",
            "        Result::Err(e) => {\n",
            "            let code = match e { Code::Bad => { 1 }, Code::Worse => { 2 } };\n",
            "            Pair(a: code, b: p.b)\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let p1 = pipeline(10, Option::Some(5), 2);\n",
            "    print(p1.a, \":\", p1.b);\n",
            "    let p2 = pipeline(true, Option::None, 0);\n",
            "    print(p2.a, \":\", p2.b);\n",
            "    let p3 = pipeline(true, Option::Some(false), 4);\n",
            "    print(p3.a, \":\", p3.b);\n",
            "}\n",
        ),
        concat!(
            "record Pair { a: Int, b: Int }\n",
            "variant Code { Bad, Worse }\n",
            "fn truth_i(t: Int, b: Bool) -> Bool { let keep = t; b }\n",
            "fn measure_i(t: Int, seed: Int) -> Int { let keep = t; seed }\n",
            "fn pair_from_i(t: Int, a: Int, b: Int) -> Pair { let keep = t; Pair(a: a, b: b) }\n",
            "fn res_from_i(t: Int, ok: Bool, n: Int) -> Result<Int, Code> {\n",
            "    let keep = t;\n",
            "    if ok { Result::Ok(n) } else { Result::Err(Code::Bad) }\n",
            "}\n",
            "fn has_elem_i(o: Option<Int>) -> Bool {\n",
            "    match o { Option::Some(v) => { let k = v; true }, Option::None => { false } }\n",
            "}\n",
            "fn truth_b(t: Bool, b: Bool) -> Bool { let keep = t; b }\n",
            "fn measure_b(t: Bool, seed: Int) -> Int { let keep = t; seed }\n",
            "fn pair_from_b(t: Bool, a: Int, b: Int) -> Pair { let keep = t; Pair(a: a, b: b) }\n",
            "fn res_from_b(t: Bool, ok: Bool, n: Int) -> Result<Int, Code> {\n",
            "    let keep = t;\n",
            "    if ok { Result::Ok(n) } else { Result::Err(Code::Bad) }\n",
            "}\n",
            "fn has_elem_b(o: Option<Bool>) -> Bool {\n",
            "    match o { Option::Some(v) => { let k = v; true }, Option::None => { false } }\n",
            "}\n",
            "fn pipeline_i(x: Int, o: Option<Int>, n: Int) -> Pair {\n",
            "    let g = truth_i(x, n > 1) && truth_i(x, has_elem_i(o));\n",
            "    let base = measure_i(x, n) + measure_i(x, 3);\n",
            "    let p: Pair = if g { pair_from_i(x, base, n) } else { pair_from_i(x, n, base) };\n",
            "    match res_from_i(x, g, p.a) {\n",
            "        Result::Ok(v) => { Pair(a: v, b: p.b) },\n",
            "        Result::Err(e) => {\n",
            "            let code = match e { Code::Bad => { 1 }, Code::Worse => { 2 } };\n",
            "            Pair(a: code, b: p.b)\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn pipeline_b(x: Bool, o: Option<Bool>, n: Int) -> Pair {\n",
            "    let g = truth_b(x, n > 1) && truth_b(x, has_elem_b(o));\n",
            "    let base = measure_b(x, n) + measure_b(x, 3);\n",
            "    let p: Pair = if g { pair_from_b(x, base, n) } else { pair_from_b(x, n, base) };\n",
            "    match res_from_b(x, g, p.a) {\n",
            "        Result::Ok(v) => { Pair(a: v, b: p.b) },\n",
            "        Result::Err(e) => {\n",
            "            let code = match e { Code::Bad => { 1 }, Code::Worse => { 2 } };\n",
            "            Pair(a: code, b: p.b)\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let p1 = pipeline_i(10, Option::Some(5), 2);\n",
            "    print(p1.a, \":\", p1.b);\n",
            "    let p2 = pipeline_b(true, Option::None, 0);\n",
            "    print(p2.a, \":\", p2.b);\n",
            "    let p3 = pipeline_b(true, Option::Some(false), 4);\n",
            "    print(p3.a, \":\", p3.b);\n",
            "}\n",
        ),
        "5:2\n1:3\n7:4\n",
    );
}

#[test]
fn variant_mode_cycle_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "variant_cycle32",
        concat!(
            "variant Mode { Off, On(Int) }\n",
            "fn hold<T: Copy>(v: T, k: Int) -> T {\n",
            "    let mut cur: T = v;\n",
            "    if k > 1 { cur = v; }\n",
            "    cur\n",
            "}\n",
            "fn echo_opt<T: Copy>(o: Option<T>, fb: T) -> T {\n",
            "    match o { Option::Some(x) => { x }, Option::None => { fb } }\n",
            "}\n",
            "fn cycle<T: Copy>(v: T, steps: Int) -> T {\n",
            "    let mut acc = v;\n",
            "    let mut i = 0;\n",
            "    while i < steps {\n",
            "        i = i + 1;\n",
            "        acc = hold(echo_opt(Option::Some(acc), v), i);\n",
            "    }\n",
            "    hold(echo_opt(Option::None, acc), 0)\n",
            "}\n",
            "fn main() {\n",
            "    let a = cycle(Mode::On(4), 3);\n",
            "    let b = cycle(Mode::Off, 2);\n",
            "    match a { Mode::Off => { print(\"A off\"); }, Mode::On(n) => { print(\"A on \", n); } }\n",
            "    match b { Mode::Off => { print(\"B off\"); }, Mode::On(n) => { print(\"B on \", n); } }\n",
            "    print(cycle(7, 4));\n",
            "}\n",
        ),
        concat!(
            "variant Mode { Off, On(Int) }\n",
            "fn hold<T: Copy>(v: T, k: Int) -> T {\n",
            "    let mut cur: T = v;\n",
            "    if k > 1 { cur = v; }\n",
            "    cur\n",
            "}\n",
            "fn echo_opt<T: Copy>(o: Option<T>, fb: T) -> T {\n",
            "    match o { Option::Some(x) => { x }, Option::None => { fb } }\n",
            "}\n",
            "fn cycle<T: Copy>(v: T, steps: Int) -> T {\n",
            "    let mut acc = v;\n",
            "    let mut i = 0;\n",
            "    while i < steps {\n",
            "        i = i + 1;\n",
            "        acc = hold(echo_opt(Option::Some(acc), v), i);\n",
            "    }\n",
            "    hold(echo_opt(Option::None, acc), 0)\n",
            "}\n",
            "fn hold_m(v: Mode, k: Int) -> Mode {\n",
            "    let mut cur: Mode = v;\n",
            "    if k > 1 { cur = v; }\n",
            "    cur\n",
            "}\n",
            "fn echo_opt_m(o: Option<Mode>, fb: Mode) -> Mode {\n",
            "    match o { Option::Some(x) => { x }, Option::None => { fb } }\n",
            "}\n",
            "fn cycle_m(v: Mode, steps: Int) -> Mode {\n",
            "    let mut acc = v;\n",
            "    let mut i = 0;\n",
            "    while i < steps {\n",
            "        i = i + 1;\n",
            "        acc = hold_m(echo_opt_m(Option::Some(acc), v), i);\n",
            "    }\n",
            "    hold_m(echo_opt_m(Option::None, acc), 0)\n",
            "}\n",
            "fn hold_i(v: Int, k: Int) -> Int {\n",
            "    let mut cur: Int = v;\n",
            "    if k > 1 { cur = v; }\n",
            "    cur\n",
            "}\n",
            "fn echo_opt_i(o: Option<Int>, fb: Int) -> Int {\n",
            "    match o { Option::Some(x) => { x }, Option::None => { fb } }\n",
            "}\n",
            "fn cycle_i(v: Int, steps: Int) -> Int {\n",
            "    let mut acc = v;\n",
            "    let mut i = 0;\n",
            "    while i < steps {\n",
            "        i = i + 1;\n",
            "        acc = hold_i(echo_opt_i(Option::Some(acc), v), i);\n",
            "    }\n",
            "    hold_i(echo_opt_i(Option::None, acc), 0)\n",
            "}\n",
            "fn main() {\n",
            "    let a = cycle_m(Mode::On(4), 3);\n",
            "    let b = cycle_m(Mode::Off, 2);\n",
            "    match a { Mode::Off => { print(\"A off\"); }, Mode::On(n) => { print(\"A on \", n); } }\n",
            "    match b { Mode::Off => { print(\"B off\"); }, Mode::On(n) => { print(\"B on \", n); } }\n",
            "    print(cycle_i(7, 4));\n",
            "}\n",
        ),
        "A on 4\nB off\n7\n",
    );
}

#[test]
fn nested_option_and_value_args_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "tri_t32",
        concat!(
            "fn keep_first<T: Copy>(a: T, b: T, o: Option<T>, pick: Int) -> T {\n",
            "    if pick == 0 {\n",
            "        match o { Option::Some(v) => { v }, Option::None => { a } }\n",
            "    } else if pick == 1 {\n",
            "        b\n",
            "    } else {\n",
            "        a\n",
            "    }\n",
            "}\n",
            "fn tri<T: Copy>(x: T, y: T, z: T, mode: Int) -> T {\n",
            "    let w = keep_first(x, y, Option::Some(z), mode % 3);\n",
            "    keep_first(w, keep_first(y, z, Option::None, mode), Option::Some(x), 0)\n",
            "}\n",
            "fn main() {\n",
            "    print(tri(1, 2, 3, 0));\n",
            "    print(tri(1, 2, 3, 1));\n",
            "    print(tri(1, 2, 3, 4));\n",
            "    if tri(true, false, true, 1) { print(1); } else { print(0); }\n",
            "    if tri(false, true, false, 4) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn keep_first_i(a: Int, b: Int, o: Option<Int>, pick: Int) -> Int {\n",
            "    if pick == 0 {\n",
            "        match o { Option::Some(v) => { v }, Option::None => { a } }\n",
            "    } else if pick == 1 {\n",
            "        b\n",
            "    } else {\n",
            "        a\n",
            "    }\n",
            "}\n",
            "fn keep_first_b(a: Bool, b: Bool, o: Option<Bool>, pick: Int) -> Bool {\n",
            "    if pick == 0 {\n",
            "        match o { Option::Some(v) => { v }, Option::None => { a } }\n",
            "    } else if pick == 1 {\n",
            "        b\n",
            "    } else {\n",
            "        a\n",
            "    }\n",
            "}\n",
            "fn tri_i(x: Int, y: Int, z: Int, mode: Int) -> Int {\n",
            "    let w = keep_first_i(x, y, Option::Some(z), mode % 3);\n",
            "    keep_first_i(w, keep_first_i(y, z, Option::None, mode), Option::Some(x), 0)\n",
            "}\n",
            "fn tri_b(x: Bool, y: Bool, z: Bool, mode: Int) -> Bool {\n",
            "    let w = keep_first_b(x, y, Option::Some(z), mode % 3);\n",
            "    keep_first_b(w, keep_first_b(y, z, Option::None, mode), Option::Some(x), 0)\n",
            "}\n",
            "fn main() {\n",
            "    print(tri_i(1, 2, 3, 0));\n",
            "    print(tri_i(1, 2, 3, 1));\n",
            "    print(tri_i(1, 2, 3, 4));\n",
            "    if tri_b(true, false, true, 1) { print(1); } else { print(0); }\n",
            "    if tri_b(false, true, false, 4) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "1\n1\n1\n1\n0\n",
    );
}
