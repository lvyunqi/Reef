//! Cross-feature native AOT differential tests (batch 25):
//! side-effect evaluation order across generic arguments and && / || short-circuit
//! operands; nested type-growing instantiation (Option<T> -> Option<Option<T>> via
//! template-to-template calls); three-level Option<T> match unwrapping with bare
//! Option::None branch tails; mutable Option<T> loop carry with conditional break
//! and diverging match exits; variant and nested record sources into Option<T>;
//! and inner concrete Result<Int, E> matches with early Option<T> returns.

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
fn eval_order_shortcircuit_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "eval_sc_batch25",
        concat!(
            "fn trace_i(n: Int, v: Int) -> Int { print(n); v }\n",
            "fn trace_b(n: Int, b: Bool) -> Bool { print(n); b }\n",
            "fn choose_pair<T: Copy>(a: T, b: T, first: Bool) -> T { if first { a } else { b } }\n",
            "fn short<T: Copy>(t: T, x: Bool, y: Bool) -> Bool {\n",
            "    let left = x && trace_b(11, y) || trace_b(12, true);\n",
            "    let right = y || trace_b(13, x) && trace_b(14, false);\n",
            "    left == right\n",
            "}\n",
            "fn main() {\n",
            "    discard choose_pair(trace_i(1, 10), trace_i(2, 20), trace_b(3, true));\n",
            "    print(short(7, true, false));\n",
            "}\n",
        ),
        concat!(
            "fn trace_i(n: Int, v: Int) -> Int { print(n); v }\n",
            "fn trace_b(n: Int, b: Bool) -> Bool { print(n); b }\n",
            "fn choose_pair_i(a: Int, b: Int, first: Bool) -> Int { if first { a } else { b } }\n",
            "fn short_i(t: Int, x: Bool, y: Bool) -> Bool {\n",
            "    let left = x && trace_b(11, y) || trace_b(12, true);\n",
            "    let right = y || trace_b(13, x) && trace_b(14, false);\n",
            "    left == right\n",
            "}\n",
            "fn main() {\n",
            "    discard choose_pair_i(trace_i(1, 10), trace_i(2, 20), trace_b(3, true));\n",
            "    print(short_i(7, true, false));\n",
            "}\n",
        ),
        "1\n2\n3\n11\n12\n13\n14\nfalse\n",
    );
}

#[test]
fn type_growing_nested_box_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "type_grow_b25",
        concat!(
            "fn box_u<U: Copy>(v: U) -> Option<U> { Option::Some(v) }\n",
            "fn nest<T: Copy>(t: T, keep: Bool) -> Option<Option<T>> {\n",
            "    let inner = box_u(t);\n",
            "    if keep { box_u(inner) } else { Option::None }\n",
            "}\n",
            "fn main() {\n",
            "    match nest(5, true) {\n",
            "        Option::Some(o) => {\n",
            "            match o {\n",
            "                Option::Some(v) => { print(v); },\n",
            "                Option::None => { print(0); },\n",
            "            }\n",
            "        },\n",
            "        Option::None => { print(-1); },\n",
            "    }\n",
            "    match nest(true, false) {\n",
            "        Option::Some(o) => { print(1); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "fn box_u_i(v: Int) -> Option<Int> { Option::Some(v) }\n",
            "fn box_u_oi(v: Option<Int>) -> Option<Option<Int>> { Option::Some(v) }\n",
            "fn box_u_b(v: Bool) -> Option<Bool> { Option::Some(v) }\n",
            "fn nest_i(t: Int, keep: Bool) -> Option<Option<Int>> {\n",
            "    let inner = box_u_i(t);\n",
            "    if keep { box_u_oi(inner) } else { Option::None }\n",
            "}\n",
            "fn nest_b(t: Bool, keep: Bool) -> Option<Option<Bool>> {\n",
            "    let inner = box_u_b(t);\n",
            "    if keep { box_u_oi_bool(inner) } else { Option::None }\n",
            "}\n",
            "fn box_u_oi_bool(v: Option<Bool>) -> Option<Option<Bool>> { Option::Some(v) }\n",
            "fn main() {\n",
            "    match nest_i(5, true) {\n",
            "        Option::Some(o) => {\n",
            "            match o {\n",
            "                Option::Some(v) => { print(v); },\n",
            "                Option::None => { print(0); },\n",
            "            }\n",
            "        },\n",
            "        Option::None => { print(-1); },\n",
            "    }\n",
            "    match nest_b(true, false) {\n",
            "        Option::Some(o) => { print(1); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "}\n",
        ),
        "5\n0\n",
    );
}

#[test]
fn double_option_none_branches_match_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "dbl_opt_b25",
        concat!(
            "fn deep_opt<T: Copy>(t: T, n: Int) -> Option<Option<T>> {\n",
            "    match n {\n",
            "        0 => { Option::Some(if n == 0 { Option::Some(t) } else { Option::None }) },\n",
            "        1 => { Option::Some(Option::None) },\n",
            "        _ => { Option::None },\n",
            "    }\n",
            "}\n",
            "fn count<T: Copy>(o: Option<Option<T>>, d: T) -> T {\n",
            "    match o {\n",
            "        Option::Some(inner) => {\n",
            "            match inner {\n",
            "                Option::Some(v) => { v },\n",
            "                Option::None => { d },\n",
            "            }\n",
            "        },\n",
            "        Option::None => { d },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(count(deep_opt(3, 0), 9));\n",
            "    print(count(deep_opt(3, 1), 8));\n",
            "    print(count(deep_opt(3, 2), 7));\n",
            "}\n",
        ),
        concat!(
            "fn deep_opt_i(t: Int, n: Int) -> Option<Option<Int>> {\n",
            "    match n {\n",
            "        0 => { Option::Some(if n == 0 { Option::Some(t) } else { Option::None }) },\n",
            "        1 => { Option::Some(Option::None) },\n",
            "        _ => { Option::None },\n",
            "    }\n",
            "}\n",
            "fn count_i(o: Option<Option<Int>>, d: Int) -> Int {\n",
            "    match o {\n",
            "        Option::Some(inner) => {\n",
            "            match inner {\n",
            "                Option::Some(v) => { v },\n",
            "                Option::None => { d },\n",
            "            }\n",
            "        },\n",
            "        Option::None => { d },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(count_i(deep_opt_i(3, 0), 9));\n",
            "    print(count_i(deep_opt_i(3, 1), 8));\n",
            "    print(count_i(deep_opt_i(3, 2), 7));\n",
            "}\n",
        ),
        "3\n8\n7\n",
    );
}

#[test]
fn mutable_opt_loop_carry_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "mut_opt_loop_b25",
        concat!(
            "fn loop_state<T: Copy>(t: T, start: Int, stop: Int) -> T {\n",
            "    let mut cur: Option<T> = Option::None;\n",
            "    let mut i = start;\n",
            "    while i < stop {\n",
            "        i = i + 1;\n",
            "        if i == 2 {\n",
            "            cur = if i > 1 { Option::Some(t) } else { Option::None };\n",
            "        } else {\n",
            "            cur = Option::None;\n",
            "        }\n",
            "        if i == stop && i > 10 {\n",
            "            match cur {\n",
            "                Option::Some(v) => { return v; },\n",
            "                Option::None => { return t; },\n",
            "            }\n",
            "        }\n",
            "        if i == 4 {\n",
            "            break;\n",
            "        }\n",
            "    }\n",
            "    match cur {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_state(42, 0, 3));\n",
            "    print(loop_state(99, 10, 12));\n",
            "}\n",
        ),
        concat!(
            "fn loop_state_i(t: Int, start: Int, stop: Int) -> Int {\n",
            "    let mut cur: Option<Int> = Option::None;\n",
            "    let mut i = start;\n",
            "    while i < stop {\n",
            "        i = i + 1;\n",
            "        if i == 2 {\n",
            "            cur = if i > 1 { Option::Some(t) } else { Option::None };\n",
            "        } else {\n",
            "            cur = Option::None;\n",
            "        }\n",
            "        if i == stop && i > 10 {\n",
            "            match cur {\n",
            "                Option::Some(v) => { return v; },\n",
            "                Option::None => { return t; },\n",
            "            }\n",
            "        }\n",
            "        if i == 4 {\n",
            "            break;\n",
            "        }\n",
            "    }\n",
            "    match cur {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_state_i(42, 0, 3));\n",
            "    print(loop_state_i(99, 10, 12));\n",
            "}\n",
        ),
        "42\n99\n",
    );
}

#[test]
fn variant_seed_to_option_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "seed_opt_b25",
        concat!(
            "record Point { x: Int, y: Int }\n",
            "variant Seed { Empty, Val(Point), Flag(Bool) }\n",
            "fn seed_to_opt<T: Copy>(s: Seed, t: T, n: Int) -> T {\n",
            "    let chosen: Option<T> = match s {\n",
            "        Seed::Empty => { Option::None },\n",
            "        Seed::Val(p) => { if p.x > n { Option::Some(t) } else { Option::None } },\n",
            "        Seed::Flag(b) => { if b { Option::Some(t) } else { Option::None } },\n",
            "    };\n",
            "    match chosen {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(seed_to_opt(Seed::Val(Point(x: 9, y: 1)), 42, 5));\n",
            "    print(seed_to_opt(Seed::Val(Point(x: 2, y: 1)), 43, 5));\n",
            "    print(seed_to_opt(Seed::Flag(true), 44, 5));\n",
            "    print(seed_to_opt(Seed::Empty, 45, 5));\n",
            "}\n",
        ),
        concat!(
            "record Point { x: Int, y: Int }\n",
            "variant Seed { Empty, Val(Point), Flag(Bool) }\n",
            "fn seed_to_opt_i(s: Seed, t: Int, n: Int) -> Int {\n",
            "    let chosen: Option<Int> = match s {\n",
            "        Seed::Empty => { Option::None },\n",
            "        Seed::Val(p) => { if p.x > n { Option::Some(t) } else { Option::None } },\n",
            "        Seed::Flag(b) => { if b { Option::Some(t) } else { Option::None } },\n",
            "    };\n",
            "    match chosen {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(seed_to_opt_i(Seed::Val(Point(x: 9, y: 1)), 42, 5));\n",
            "    print(seed_to_opt_i(Seed::Val(Point(x: 2, y: 1)), 43, 5));\n",
            "    print(seed_to_opt_i(Seed::Flag(true), 44, 5));\n",
            "    print(seed_to_opt_i(Seed::Empty, 45, 5));\n",
            "}\n",
        ),
        "42\n43\n44\n45\n",
    );
}

#[test]
fn inner_result_to_option_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "inner_res_opt_b25",
        concat!(
            "variant LowErr { Bad, Worse(Int) }\n",
            "fn low_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n < 0 {\n",
            "        Result::Err(LowErr::Worse(n))\n",
            "    } else if n == 0 {\n",
            "        Result::Err(LowErr::Bad)\n",
            "    } else {\n",
            "        Result::Ok(n)\n",
            "    }\n",
            "}\n",
            "fn fallback_or_t<T: Copy>(t: T, n: Int) -> Option<T> {\n",
            "    if n == 99 {\n",
            "        return Option::Some(t);\n",
            "    }\n",
            "    let a = match low_res(n) {\n",
            "        Result::Ok(v) => { v },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { return Option::None; },\n",
            "                LowErr::Worse(x) => { 0 - x },\n",
            "            }\n",
            "        },\n",
            "    };\n",
            "    if a > 3 {\n",
            "        Option::Some(t)\n",
            "    } else {\n",
            "        Option::None\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    match fallback_or_t(11, 5) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_t(12, -7) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_t(13, 0) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_t(14, 99) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "variant LowErr { Bad, Worse(Int) }\n",
            "fn low_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n < 0 {\n",
            "        Result::Err(LowErr::Worse(n))\n",
            "    } else if n == 0 {\n",
            "        Result::Err(LowErr::Bad)\n",
            "    } else {\n",
            "        Result::Ok(n)\n",
            "    }\n",
            "}\n",
            "fn fallback_or_i(t: Int, n: Int) -> Option<Int> {\n",
            "    if n == 99 {\n",
            "        return Option::Some(t);\n",
            "    }\n",
            "    let a = match low_res(n) {\n",
            "        Result::Ok(v) => { v },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { return Option::None; },\n",
            "                LowErr::Worse(x) => { 0 - x },\n",
            "            }\n",
            "        },\n",
            "    };\n",
            "    if a > 3 {\n",
            "        Option::Some(t)\n",
            "    } else {\n",
            "        Option::None\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    match fallback_or_i(11, 5) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_i(12, -7) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_i(13, 0) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match fallback_or_i(14, 99) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "}\n",
        ),
        "11\n12\n0\n14\n",
    );
}
