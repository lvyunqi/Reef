//! Cross-feature native AOT differential tests (batch 26):
//! closed variants (`Color`), records (`Point`), and `Option<Int>` themselves
//! used as `T` inside the same `wrap_opt`/`unwrap_or` templates, including
//! nested `Option<Option<Color>>` and `Option<Option<Int>>` tag/payload layouts;
//! same-type `Option<T>` recursion carrying sibling `Option::None` parameters
//! to a base-case `match`; assigning to an outer mutable `let mut acc: T` from
//! inside nested `match` value-block arms and inner blocks; and selecting `T`
//! through a `record` field boolean branch.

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
fn variant_opt_t_layout_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "var_opt_t26",
        concat!(
            "record Point { x: Int, y: Int }\n",
            "variant Color { Red, Green(Int) }\n",
            "fn wrap_opt<T: Copy>(v: T, on: Bool) -> Option<T> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn unwrap_or<T: Copy>(o: Option<T>, d: T) -> T {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
            "}\n",
            "fn color_score(c: Color) -> Int {\n",
            "    match c { Color::Red => { 1 }, Color::Green(n) => { 10 + n } }\n",
            "}\n",
            "fn sum_all(o: Option<Option<Color>>) -> Int {\n",
            "    match o {\n",
            "        Option::Some(inner) => { match inner { Option::Some(c) => { color_score(c) }, Option::None => { 100 } } },\n",
            "        Option::None => { 200 },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(sum_all(wrap_opt(wrap_opt(Color::Green(4), true), true)));\n",
            "    print(sum_all(wrap_opt(wrap_opt(Color::Red, true), true)));\n",
            "    print(sum_all(wrap_opt(wrap_opt(Color::Green(7), false), true)));\n",
            "    print(sum_all(wrap_opt(wrap_opt(Color::Green(7), true), false)));\n",
            "    let p = unwrap_or(wrap_opt(Point(x: 8, y: 9), true), Point(x: 0, y: 0));\n",
            "    print(p.x * 100 + p.y);\n",
            "    let oi = unwrap_or(wrap_opt(wrap_opt(55, true), false), Option::None);\n",
            "    print(unwrap_or(oi, -1));\n",
            "}\n",
        ),
        concat!(
            "record Point { x: Int, y: Int }\n",
            "variant Color { Red, Green(Int) }\n",
            "fn wrap_opt_c(v: Color, on: Bool) -> Option<Color> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn wrap_opt_p(v: Point, on: Bool) -> Option<Point> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn wrap_opt_oi(v: Int, on: Bool) -> Option<Int> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn wrap_opt_oo(v: Option<Color>, on: Bool) -> Option<Option<Color>> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn wrap_opt_oi_outer(v: Option<Int>, on: Bool) -> Option<Option<Int>> { if on { Option::Some(v) } else { Option::None } }\n",
            "fn unwrap_or_p(o: Option<Point>, d: Point) -> Point {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
            "}\n",
            "fn unwrap_or_o(o: Option<Option<Int>>, d: Option<Int>) -> Option<Int> {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
            "}\n",
            "fn unwrap_or_i(o: Option<Int>, d: Int) -> Int {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
            "}\n",
            "fn color_score(c: Color) -> Int {\n",
            "    match c { Color::Red => { 1 }, Color::Green(n) => { 10 + n } }\n",
            "}\n",
            "fn sum_all(o: Option<Option<Color>>) -> Int {\n",
            "    match o {\n",
            "        Option::Some(inner) => { match inner { Option::Some(c) => { color_score(c) }, Option::None => { 100 } } },\n",
            "        Option::None => { 200 },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(sum_all(wrap_opt_oo(wrap_opt_c(Color::Green(4), true), true)));\n",
            "    print(sum_all(wrap_opt_oo(wrap_opt_c(Color::Red, true), true)));\n",
            "    print(sum_all(wrap_opt_oo(wrap_opt_c(Color::Green(7), false), true)));\n",
            "    print(sum_all(wrap_opt_oo(wrap_opt_c(Color::Green(7), true), false)));\n",
            "    let p = unwrap_or_p(wrap_opt_p(Point(x: 8, y: 9), true), Point(x: 0, y: 0));\n",
            "    print(p.x * 100 + p.y);\n",
            "    let oi = unwrap_or_o(wrap_opt_oi_outer(wrap_opt_oi(55, true), false), Option::None);\n",
            "    print(unwrap_or_i(oi, -1));\n",
            "}\n",
        ),
        "14\n1\n100\n200\n809\n-1\n",
    );
}

#[test]
fn option_recursion_convergence_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "opt_rec_cnv26",
        concat!(
            "fn last_non_none<T: Copy>(cur: Option<T>, next: Option<T>, fallback: T, steps: Int) -> T {\n",
            "    if steps <= 0 {\n",
            "        match cur {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { fallback },\n",
            "        }\n",
            "    } else {\n",
            "        last_non_none(next, Option::Some(fallback), fallback, steps - 1)\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(last_non_none(Option::Some(1), Option::None, 9, 3));\n",
            "    print(last_non_none(Option::None, Option::None, 7, 2));\n",
            "    print(last_non_none(Option::Some(true), Option::Some(false), false, 1));\n",
            "}\n",
        ),
        concat!(
            "fn last_non_none_i(cur: Option<Int>, next: Option<Int>, fallback: Int, steps: Int) -> Int {\n",
            "    if steps <= 0 {\n",
            "        match cur {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { fallback },\n",
            "        }\n",
            "    } else {\n",
            "        last_non_none_i(next, Option::Some(fallback), fallback, steps - 1)\n",
            "    }\n",
            "}\n",
            "fn last_non_none_b(cur: Option<Bool>, next: Option<Bool>, fallback: Bool, steps: Int) -> Bool {\n",
            "    if steps <= 0 {\n",
            "        match cur {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { fallback },\n",
            "        }\n",
            "    } else {\n",
            "        last_non_none_b(next, Option::Some(fallback), fallback, steps - 1)\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(last_non_none_i(Option::Some(1), Option::None, 9, 3));\n",
            "    print(last_non_none_i(Option::None, Option::None, 7, 2));\n",
            "    print(last_non_none_b(Option::Some(true), Option::Some(false), false, 1));\n",
            "}\n",
        ),
        "9\n7\nfalse\n",
    );
}

#[test]
fn outer_mut_assign_in_value_block_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "outer_mut26",
        concat!(
            "fn outer_mut<T: Copy>(t: T, n: Int) -> T {\n",
            "    let mut acc: T = t;\n",
            "    let mut count = 0;\n",
            "    while count < n {\n",
            "        count = count + 1;\n",
            "        let step = match n {\n",
            "            0 => { acc = t; 0 },\n",
            "            1 => { acc = t; 1 },\n",
            "            _ => { { acc = t; } 2 },\n",
            "        };\n",
            "        discard step;\n",
            "        if count > 2 { break; }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(outer_mut(41, 0));\n",
            "    print(outer_mut(42, 3));\n",
            "    print(outer_mut(true, 5));\n",
            "}\n",
        ),
        concat!(
            "fn outer_mut_i(t: Int, n: Int) -> Int {\n",
            "    let mut acc: Int = t;\n",
            "    let mut count = 0;\n",
            "    while count < n {\n",
            "        count = count + 1;\n",
            "        let step = match n {\n",
            "            0 => { acc = t; 0 },\n",
            "            1 => { acc = t; 1 },\n",
            "            _ => { { acc = t; } 2 },\n",
            "        };\n",
            "        discard step;\n",
            "        if count > 2 { break; }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn outer_mut_b(t: Bool, n: Int) -> Bool {\n",
            "    let mut acc: Bool = t;\n",
            "    let mut count = 0;\n",
            "    while count < n {\n",
            "        count = count + 1;\n",
            "        let step = match n {\n",
            "            0 => { acc = t; 0 },\n",
            "            1 => { acc = t; 1 },\n",
            "            _ => { { acc = t; } 2 },\n",
            "        };\n",
            "        discard step;\n",
            "        if count > 2 { break; }\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(outer_mut_i(41, 0));\n",
            "    print(outer_mut_i(42, 3));\n",
            "    print(outer_mut_b(true, 5));\n",
            "}\n",
        ),
        "41\n42\ntrue\n",
    );
}

#[test]
fn record_field_branch_with_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "pair2_pick26",
        concat!(
            "record Pair2 { first: Int, second: Bool }\n",
            "fn pick_field<T: Copy>(a: Pair2, b: Pair2, t: T) -> T {\n",
            "    let chosen = if a.second { a.first } else { b.first };\n",
            "    if chosen > 5 { t } else { t }\n",
            "}\n",
            "fn main() {\n",
            "    print(pick_field(Pair2(first: 6, second: true), Pair2(first: 2, second: false), 77));\n",
            "    print(pick_field(Pair2(first: 1, second: true), Pair2(first: 2, second: false), true));\n",
            "}\n",
        ),
        concat!(
            "record Pair2 { first: Int, second: Bool }\n",
            "fn pick_field_i(a: Pair2, b: Pair2, t: Int) -> Int {\n",
            "    let chosen = if a.second { a.first } else { b.first };\n",
            "    if chosen > 5 { t } else { t }\n",
            "}\n",
            "fn pick_field_b(a: Pair2, b: Pair2, t: Bool) -> Bool {\n",
            "    let chosen = if a.second { a.first } else { b.first };\n",
            "    if chosen > 5 { t } else { t }\n",
            "}\n",
            "fn main() {\n",
            "    print(pick_field_i(Pair2(first: 6, second: true), Pair2(first: 2, second: false), 77));\n",
            "    print(pick_field_b(Pair2(first: 1, second: true), Pair2(first: 2, second: false), true));\n",
            "}\n",
        ),
        "77\ntrue\n",
    );
}
