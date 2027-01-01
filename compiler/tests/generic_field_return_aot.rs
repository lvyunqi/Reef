//! Cross-feature native AOT differential tests (batch 37):
//! values read from nested record fields passed into generic templates and
//! stored back into freshly constructed records; early `return` inside
//! nested value blocks and `match` arms on `Option<T>`; and `Option<Option<T>>`
//! peeled and rewrapped through chained template calls.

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
fn nested_record_fields_through_generic_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "rfield37",
        concat!(
            "record Inner { left: Int, right: Int }\n",
            "record Outer { one: Inner, two: Inner, tag: Int }\n",
            "fn pick_inner<T: Copy>(t: T, a: Inner, b: Inner, first: Bool) -> Inner {\n",
            "    let k = t;\n",
            "    if first { a } else { b }\n",
            "}\n",
            "fn swap_outer<T: Copy>(t: T, o: Outer, n: Int) -> Outer {\n",
            "    let k = t;\n",
            "    let first = pick_inner(t, o.one, o.two, n % 2 == 0);\n",
            "    let second = pick_inner(t, o.two, o.one, n > 2);\n",
            "    Outer(one: second, two: first, tag: o.tag + n)\n",
            "}\n",
            "fn field_out<T: Copy>(x: T, o: Outer) -> Int {\n",
            "    let p = swap_outer(x, o, 3);\n",
            "    p.one.left * 100 + p.one.right * 10 + p.two.left + p.tag\n",
            "}\n",
            "fn main() {\n",
            "    let a = Inner(left: 1, right: 2);\n",
            "    let b = Inner(left: 3, right: 4);\n",
            "    let o = Outer(one: a, two: b, tag: 7);\n",
            "    print(field_out(9, o));\n",
            "    print(field_out(true, o));\n",
            "}\n",
        ),
        concat!(
            "record Inner { left: Int, right: Int }\n",
            "record Outer { one: Inner, two: Inner, tag: Int }\n",
            "fn pick_inner_i(t: Int, a: Inner, b: Inner, first: Bool) -> Inner {\n",
            "    let k = t;\n",
            "    if first { a } else { b }\n",
            "}\n",
            "fn swap_outer_i(t: Int, o: Outer, n: Int) -> Outer {\n",
            "    let k = t;\n",
            "    let first = pick_inner_i(t, o.one, o.two, n % 2 == 0);\n",
            "    let second = pick_inner_i(t, o.two, o.one, n > 2);\n",
            "    Outer(one: second, two: first, tag: o.tag + n)\n",
            "}\n",
            "record Inner { left: Int, right: Int }\n",
            "record Outer { one: Inner, two: Inner, tag: Int }\n",
            "fn pick_inner_b(t: Bool, a: Inner, b: Inner, first: Bool) -> Inner {\n",
            "    let k = t;\n",
            "    if first { a } else { b }\n",
            "}\n",
            "fn swap_outer_b(t: Bool, o: Outer, n: Int) -> Outer {\n",
            "    let k = t;\n",
            "    let first = pick_inner_b(t, o.one, o.two, n % 2 == 0);\n",
            "    let second = pick_inner_b(t, o.two, o.one, n > 2);\n",
            "    Outer(one: second, two: first, tag: o.tag + n)\n",
            "}\n",
            "fn field_out_i(x: Int, o: Outer) -> Int {\n",
            "    let p = swap_outer_i(x, o, 3);\n",
            "    p.one.left * 100 + p.one.right * 10 + p.two.left + p.tag\n",
            "}\n",
            "fn field_out_b(x: Bool, o: Outer) -> Int {\n",
            "    let p = swap_outer_b(x, o, 3);\n",
            "    p.one.left * 100 + p.one.right * 10 + p.two.left + p.tag\n",
            "}\n",
            "fn main() {\n",
            "    let a = Inner(left: 1, right: 2);\n",
            "    let b = Inner(left: 3, right: 4);\n",
            "    let o = Outer(one: a, two: b, tag: 7);\n",
            "    print(field_out_i(9, o));\n",
            "    print(field_out_b(true, o));\n",
            "}\n",
        ),
        "353\n353\n",
    );
}

#[test]
fn early_return_from_nested_value_blocks_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "eret37",
        concat!(
            "fn early_mix<T: Copy>(o: Option<T>, fallback: T, mode: Int) -> T {\n",
            "    let wrapped = {\n",
            "        if mode < 0 {\n",
            "            return fallback;\n",
            "        }\n",
            "        match o {\n",
            "            Option::Some(v) => { if mode == 1 { return v; } v },\n",
            "            Option::None => { if mode == 2 { return fallback; } fallback }\n",
            "        }\n",
            "    };\n",
            "    wrapped\n",
            "}\n",
            "fn call_wrap<T: Copy>(x: T, m: Int) -> T {\n",
            "    let a = early_mix(Option::Some(x), x, m);\n",
            "    early_mix(Option::None, a, 2)\n",
            "}\n",
            "fn main() {\n",
            "    print(call_wrap(5, -1));\n",
            "    print(call_wrap(5, 1));\n",
            "    print(call_wrap(5, 2));\n",
            "    print(call_wrap(5, 3));\n",
            "    if call_wrap(true, -1) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn early_mix_i(o: Option<Int>, fallback: Int, mode: Int) -> Int {\n",
            "    let wrapped = {\n",
            "        if mode < 0 {\n",
            "            return fallback;\n",
            "        }\n",
            "        match o {\n",
            "            Option::Some(v) => { if mode == 1 { return v; } v },\n",
            "            Option::None => { if mode == 2 { return fallback; } fallback }\n",
            "        }\n",
            "    };\n",
            "    wrapped\n",
            "}\n",
            "fn call_wrap_i(x: Int, m: Int) -> Int {\n",
            "    let a = early_mix_i(Option::Some(x), x, m);\n",
            "    early_mix_i(Option::None, a, 2)\n",
            "}\n",
            "fn early_mix_b(o: Option<Bool>, fallback: Bool, mode: Int) -> Bool {\n",
            "    let wrapped = {\n",
            "        if mode < 0 {\n",
            "            return fallback;\n",
            "        }\n",
            "        match o {\n",
            "            Option::Some(v) => { if mode == 1 { return v; } v },\n",
            "            Option::None => { if mode == 2 { return fallback; } fallback }\n",
            "        }\n",
            "    };\n",
            "    wrapped\n",
            "}\n",
            "fn call_wrap_b(x: Bool, m: Int) -> Bool {\n",
            "    let a = early_mix_b(Option::Some(x), x, m);\n",
            "    early_mix_b(Option::None, a, 2)\n",
            "}\n",
            "fn main() {\n",
            "    print(call_wrap_i(5, -1));\n",
            "    print(call_wrap_i(5, 1));\n",
            "    print(call_wrap_i(5, 2));\n",
            "    print(call_wrap_i(5, 3));\n",
            "    if call_wrap_b(true, -1) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "5\n5\n5\n5\n1\n",
    );
}

#[test]
fn nested_option_peel_and_rewrap_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "peel37",
        concat!(
            "fn peel_one<T: Copy>(oo: Option<Option<T>>, fb: T) -> Option<T> {\n",
            "    match oo {\n",
            "        Option::Some(inner) => {\n",
            "            match inner {\n",
            "                Option::Some(v) => { Option::Some(v) },\n",
            "                Option::None => { Option::None }\n",
            "            }\n",
            "        },\n",
            "        Option::None => { Option::Some(fb) }\n",
            "    }\n",
            "}\n",
            "fn chain_peel<T: Copy>(x: T, y: T) -> T {\n",
            "    let oo: Option<Option<T>> = Option::Some(Option::Some(x));\n",
            "    let o1 = peel_one(oo, y);\n",
            "    let oo2: Option<Option<T>> = Option::Some(o1);\n",
            "    let o2 = peel_one(oo2, y);\n",
            "    match o2 { Option::Some(v) => { v }, Option::None => { y } }\n",
            "}\n",
            "fn main() {\n",
            "    print(chain_peel(11, 22));\n",
            "    if chain_peel(true, false) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn peel_one_i(oo: Option<Option<Int>>, fb: Int) -> Option<Int> {\n",
            "    match oo {\n",
            "        Option::Some(inner) => {\n",
            "            match inner {\n",
            "                Option::Some(v) => { Option::Some(v) },\n",
            "                Option::None => { Option::None }\n",
            "            }\n",
            "        },\n",
            "        Option::None => { Option::Some(fb) }\n",
            "    }\n",
            "}\n",
            "fn chain_peel_i(x: Int, y: Int) -> Int {\n",
            "    let oo: Option<Option<Int>> = Option::Some(Option::Some(x));\n",
            "    let o1 = peel_one_i(oo, y);\n",
            "    let oo2: Option<Option<Int>> = Option::Some(o1);\n",
            "    let o2 = peel_one_i(oo2, y);\n",
            "    match o2 { Option::Some(v) => { v }, Option::None => { y } }\n",
            "}\n",
            "fn peel_one_b(oo: Option<Option<Bool>>, fb: Bool) -> Option<Bool> {\n",
            "    match oo {\n",
            "        Option::Some(inner) => {\n",
            "            match inner {\n",
            "                Option::Some(v) => { Option::Some(v) },\n",
            "                Option::None => { Option::None }\n",
            "            }\n",
            "        },\n",
            "        Option::None => { Option::Some(fb) }\n",
            "    }\n",
            "}\n",
            "fn chain_peel_b(x: Bool, y: Bool) -> Bool {\n",
            "    let oo: Option<Option<Bool>> = Option::Some(Option::Some(x));\n",
            "    let o1 = peel_one_b(oo, y);\n",
            "    let oo2: Option<Option<Bool>> = Option::Some(o1);\n",
            "    let o2 = peel_one_b(oo2, y);\n",
            "    match o2 { Option::Some(v) => { v }, Option::None => { y } }\n",
            "}\n",
            "fn main() {\n",
            "    print(chain_peel_i(11, 22));\n",
            "    if chain_peel_b(true, false) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "11\n1\n",
    );
}
