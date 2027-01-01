//! Cross-feature native AOT differential tests (batch 36):
//! an 8-parameter template mixing three `T` positions, `Option<T>` and
//! concrete `Bool`/`Int` parameters; nested `match` over two `Option<T>`
//! values driving a `T` state machine; and one template body instantiating
//! helper templates at both `T` (`t: T`) and `Int` (`x: Int`) within the same
//! arithmetic and boolean operator expressions.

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
fn eight_param_mixed_t_template_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "w8_36",
        concat!(
            "fn wide_mix<T: Copy>(a: T, b: T, c: T, flag1: Bool, flag2: Bool, n1: Int, n2: Int, o: Option<T>) -> Int {\n",
            "    let keep = o;\n",
            "    let keep2 = a;\n",
            "    if flag1 && flag2 {\n",
            "        if n1 > n2 { n1 } else { n2 }\n",
            "    } else if flag1 || flag2 {\n",
            "        let cb = keep_b(b, flag1);\n",
            "        if cb { n1 + n2 } else { n2 - n1 }\n",
            "    } else {\n",
            "        match o {\n",
            "            Option::Some(v) => { let k = v; let k2 = c; n1 * 2 + n2 },\n",
            "            Option::None => { n2 }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn keep_b<T: Copy>(t: T, b: Bool) -> Bool { let k = t; b }\n",
            "fn main() {\n",
            "    print(wide_mix(1, 2, 3, true, false, 10, 20, Option::Some(4)));\n",
            "    print(wide_mix(1, 2, 3, false, true, 5, 7, Option::None));\n",
            "    print(wide_mix(true, false, true, false, false, 3, 9, Option::Some(false)));\n",
            "    print(wide_mix(true, true, false, true, true, 6, 2, Option::None));\n",
            "}\n",
        ),
        concat!(
            "fn wide_mix_i(a: Int, b: Int, c: Int, flag1: Bool, flag2: Bool, n1: Int, n2: Int, o: Option<Int>) -> Int {\n",
            "    let keep = o;\n",
            "    let keep2 = a;\n",
            "    if flag1 && flag2 {\n",
            "        if n1 > n2 { n1 } else { n2 }\n",
            "    } else if flag1 || flag2 {\n",
            "        let cb = keep_b_i(b, flag1);\n",
            "        if cb { n1 + n2 } else { n2 - n1 }\n",
            "    } else {\n",
            "        match o {\n",
            "            Option::Some(v) => { let k = v; let k2 = c; n1 * 2 + n2 },\n",
            "            Option::None => { n2 }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn keep_b_i(t: Int, b: Bool) -> Bool { let k = t; b }\n",
            "fn wide_mix_b(a: Bool, b: Bool, c: Bool, flag1: Bool, flag2: Bool, n1: Int, n2: Int, o: Option<Bool>) -> Int {\n",
            "    let keep = o;\n",
            "    let keep2 = a;\n",
            "    if flag1 && flag2 {\n",
            "        if n1 > n2 { n1 } else { n2 }\n",
            "    } else if flag1 || flag2 {\n",
            "        let cb = keep_b_b(b, flag1);\n",
            "        if cb { n1 + n2 } else { n2 - n1 }\n",
            "    } else {\n",
            "        match o {\n",
            "            Option::Some(v) => { let k = v; let k2 = c; n1 * 2 + n2 },\n",
            "            Option::None => { n2 }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn keep_b_b(t: Bool, b: Bool) -> Bool { let k = t; b }\n",
            "fn main() {\n",
            "    print(wide_mix_i(1, 2, 3, true, false, 10, 20, Option::Some(4)));\n",
            "    print(wide_mix_i(1, 2, 3, false, true, 5, 7, Option::None));\n",
            "    print(wide_mix_b(true, false, true, false, false, 3, 9, Option::Some(false)));\n",
            "    print(wide_mix_b(true, true, false, true, true, 6, 2, Option::None));\n",
            "}\n",
        ),
        "30\n2\n15\n6\n",
    );
}

#[test]
fn nested_two_option_state_machine_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "mst36",
        concat!(
            "fn advance<T: Copy>(a: Option<T>, b: Option<T>, x: T, y: T, mode: Int) -> T {\n",
            "    match a {\n",
            "        Option::Some(va) => {\n",
            "            match b {\n",
            "                Option::Some(vb) => {\n",
            "                    if mode == 0 { va } else { vb }\n",
            "                },\n",
            "                Option::None => {\n",
            "                    if mode == 1 { va } else { x }\n",
            "                }\n",
            "            }\n",
            "        },\n",
            "        Option::None => {\n",
            "            match b {\n",
            "                Option::Some(vb) => { vb },\n",
            "                Option::None => { y }\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn run_steps<T: Copy>(s: T, t: T) -> T {\n",
            "    let r1 = advance(Option::Some(s), Option::None, t, s, 1);\n",
            "    let r2 = advance(Option::None, Option::Some(r1), s, t, 0);\n",
            "    let r3 = advance(Option::None, Option::None, r2, t, 2);\n",
            "    advance(Option::Some(r3), Option::Some(s), t, r2, 3)\n",
            "}\n",
            "fn main() {\n",
            "    print(run_steps(10, 99));\n",
            "    print(run_steps(3, 8));\n",
            "    if run_steps(true, false) { print(1); } else { print(0); }\n",
            "    if run_steps(false, true) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn advance_i(a: Option<Int>, b: Option<Int>, x: Int, y: Int, mode: Int) -> Int {\n",
            "    match a {\n",
            "        Option::Some(va) => {\n",
            "            match b {\n",
            "                Option::Some(vb) => {\n",
            "                    if mode == 0 { va } else { vb }\n",
            "                },\n",
            "                Option::None => {\n",
            "                    if mode == 1 { va } else { x }\n",
            "                }\n",
            "            }\n",
            "        },\n",
            "        Option::None => {\n",
            "            match b {\n",
            "                Option::Some(vb) => { vb },\n",
            "                Option::None => { y }\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn run_steps_i(s: Int, t: Int) -> Int {\n",
            "    let r1 = advance_i(Option::Some(s), Option::None, t, s, 1);\n",
            "    let r2 = advance_i(Option::None, Option::Some(r1), s, t, 0);\n",
            "    let r3 = advance_i(Option::None, Option::None, r2, t, 2);\n",
            "    advance_i(Option::Some(r3), Option::Some(s), t, r2, 3)\n",
            "}\n",
            "fn advance_b(a: Option<Bool>, b: Option<Bool>, x: Bool, y: Bool, mode: Int) -> Bool {\n",
            "    match a {\n",
            "        Option::Some(va) => {\n",
            "            match b {\n",
            "                Option::Some(vb) => {\n",
            "                    if mode == 0 { va } else { vb }\n",
            "                },\n",
            "                Option::None => {\n",
            "                    if mode == 1 { va } else { x }\n",
            "                }\n",
            "            }\n",
            "        },\n",
            "        Option::None => {\n",
            "            match b {\n",
            "                Option::Some(vb) => { vb },\n",
            "                Option::None => { y }\n",
            "            }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn run_steps_b(s: Bool, t: Bool) -> Bool {\n",
            "    let r1 = advance_b(Option::Some(s), Option::None, t, s, 1);\n",
            "    let r2 = advance_b(Option::None, Option::Some(r1), s, t, 0);\n",
            "    let r3 = advance_b(Option::None, Option::None, r2, t, 2);\n",
            "    advance_b(Option::Some(r3), Option::Some(s), t, r2, 3)\n",
            "}\n",
            "fn main() {\n",
            "    print(run_steps_i(10, 99));\n",
            "    print(run_steps_i(3, 8));\n",
            "    if run_steps_b(true, false) { print(1); } else { print(0); }\n",
            "    if run_steps_b(false, true) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "10\n3\n1\n0\n",
    );
}

#[test]
fn mixed_t_and_int_instance_in_one_template_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "bin36",
        concat!(
            "fn len_code<T: Copy>(v: T, base: Int, extra: Int) -> Int {\n",
            "    let k = v;\n",
            "    if extra > 0 { base + extra } else { base }\n",
            "}\n",
            "fn gate_code<T: Copy>(v: T, a: Bool, b: Bool) -> Bool {\n",
            "    let k = v;\n",
            "    a && b\n",
            "}\n",
            "fn calc<T: Copy>(t: T, x: Int, y: Int) -> Int {\n",
            "    let n = len_code(t, x, y) + len_code(x, y, 1) * 2;\n",
            "    let cond = gate_code(t, x > 0, y < 10) || (x == 0 && gate_code(x, true, y > 2));\n",
            "    if cond { n } else { n - 5 }\n",
            "}\n",
            "fn main() {\n",
            "    print(calc(3, 4, 2));\n",
            "    print(calc(true, 0, 4));\n",
            "    print(calc(false, 2, 15));\n",
            "}\n",
        ),
        concat!(
            "fn len_code_i(v: Int, base: Int, extra: Int) -> Int {\n",
            "    let k = v;\n",
            "    if extra > 0 { base + extra } else { base }\n",
            "}\n",
            "fn gate_code_i(v: Int, a: Bool, b: Bool) -> Bool {\n",
            "    let k = v;\n",
            "    a && b\n",
            "}\n",
            "fn len_code_b(v: Bool, base: Int, extra: Int) -> Int {\n",
            "    let k = v;\n",
            "    if extra > 0 { base + extra } else { base }\n",
            "}\n",
            "fn gate_code_b(v: Bool, a: Bool, b: Bool) -> Bool {\n",
            "    let k = v;\n",
            "    a && b\n",
            "}\n",
            "fn calc_i(t: Int, x: Int, y: Int) -> Int {\n",
            "    let n = len_code_i(t, x, y) + len_code_i(x, y, 1) * 2;\n",
            "    let cond = gate_code_i(t, x > 0, y < 10) || (x == 0 && gate_code_i(x, true, y > 2));\n",
            "    if cond { n } else { n - 5 }\n",
            "}\n",
            "fn calc_b(t: Bool, x: Int, y: Int) -> Int {\n",
            "    let n = len_code_b(t, x, y) + len_code_i(x, y, 1) * 2;\n",
            "    let cond = gate_code_b(t, x > 0, y < 10) || (x == 0 && gate_code_i(x, true, y > 2));\n",
            "    if cond { n } else { n - 5 }\n",
            "}\n",
            "fn main() {\n",
            "    print(calc_i(3, 4, 2));\n",
            "    print(calc_b(true, 0, 4));\n",
            "    print(calc_b(false, 2, 15));\n",
            "}\n",
        ),
        "12\n14\n44\n",
    );
}
