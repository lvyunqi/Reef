//! Cross-feature native AOT differential tests (batch 31):
//! nested `print` arguments mixing template calls and value `if` expressions;
//! `match` scrutinees produced by a template returning `Option<T>` whose arms
//! call further `Option<T>` helpers; and record-argument templates combined
//! with `Option<T>` wrapping and field projections.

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
fn nested_print_generic_args_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "np31",
        concat!(
            "fn twice<T: Copy>(x: T, label: Int) -> T { print(\"twice\", label, \":\"); x }\n",
            "fn pick_b<T: Copy>(o: Option<T>, d: T, flag: Bool) -> Bool {\n",
            "    if flag { true } else { false }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"P1:\", twice(7, 1), \",\", twice(9, 2));\n",
            "    print(\"P2:\", twice(twice(3, 3), twice(4, 4)));\n",
            "    print(\"P3:\", if pick_b(Option::Some(5), 6, true) { twice(11, 5) } else { twice(12, 6) });\n",
            "}\n",
        ),
        concat!(
            "fn twice_i(x: Int, label: Int) -> Int { print(\"twice\", label, \":\"); x }\n",
            "fn pick_b_i(o: Option<Int>, d: Int, flag: Bool) -> Bool {\n",
            "    if flag { true } else { false }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"P1:\", twice_i(7, 1), \",\", twice_i(9, 2));\n",
            "    print(\"P2:\", twice_i(twice_i(3, 3), twice_i(4, 4)));\n",
            "    print(\"P3:\", if pick_b_i(Option::Some(5), 6, true) { twice_i(11, 5) } else { twice_i(12, 6) });\n",
            "}\n",
        ),
        "twice1:\ntwice2:\nP1:7,9\ntwice3:\ntwice4:\ntwice4:\nP2:3\ntwice5:\nP3:11\n",
    );
}

#[test]
fn match_generic_scrutinee_chain_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "scr31",
        concat!(
            "fn wrap_or_opt<T: Copy>(x: T, on: Bool) -> Option<T> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn take_or<T: Copy>(o: Option<T>, fallback: T) -> T {\n",
            "    match o {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { fallback },\n",
            "    }\n",
            "}\n",
            "fn eval_mode<T: Copy>(t: T, n: Int) -> T {\n",
            "    match wrap_or_opt(t, n > 0) {\n",
            "        Option::Some(v) => { take_or(Option::Some(v), t) },\n",
            "        Option::None => { take_or(Option::None, t) },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(eval_mode(21, 1));\n",
            "    print(eval_mode(21, 0));\n",
            "    if eval_mode(true, 1) { print(1); } else { print(0); }\n",
            "    if eval_mode(false, -1) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn wrap_or_opt_i(x: Int, on: Bool) -> Option<Int> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn take_or_i(o: Option<Int>, fallback: Int) -> Int {\n",
            "    match o {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { fallback },\n",
            "    }\n",
            "}\n",
            "fn wrap_or_opt_b(x: Bool, on: Bool) -> Option<Bool> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn take_or_b(o: Option<Bool>, fallback: Bool) -> Bool {\n",
            "    match o {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { fallback },\n",
            "    }\n",
            "}\n",
            "fn eval_mode_i(t: Int, n: Int) -> Int {\n",
            "    match wrap_or_opt_i(t, n > 0) {\n",
            "        Option::Some(v) => { take_or_i(Option::Some(v), t) },\n",
            "        Option::None => { take_or_i(Option::None, t) },\n",
            "    }\n",
            "}\n",
            "fn eval_mode_b(t: Bool, n: Int) -> Bool {\n",
            "    match wrap_or_opt_b(t, n > 0) {\n",
            "        Option::Some(v) => { take_or_b(Option::Some(v), t) },\n",
            "        Option::None => { take_or_b(Option::None, t) },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(eval_mode_i(21, 1));\n",
            "    print(eval_mode_i(21, 0));\n",
            "    if eval_mode_b(true, 1) { print(1); } else { print(0); }\n",
            "    if eval_mode_b(false, -1) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "21\n21\n1\n0\n",
    );
}

#[test]
fn record_span_and_option_t_calls_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "rec_sp31",
        concat!(
            "record Span { lo: Int, hi: Int }\n",
            "fn merge_span<T: Copy>(t: T, a: Span, b: Span, use_a: Bool) -> T {\n",
            "    let chosen = if use_a { a } else { b };\n",
            "    let p = chosen.lo + chosen.hi;\n",
            "    if p > 0 { t } else { t }\n",
            "}\n",
            "fn opt_span<T: Copy>(o: Option<T>, s: Span) -> Option<T> {\n",
            "    let width = s.hi - s.lo;\n",
            "    if width > 0 { o } else { Option::None }\n",
            "}\n",
            "fn combine<T: Copy>(x: T, s1: Span, s2: Span) -> T {\n",
            "    let first = merge_span(x, s1, s2, true);\n",
            "    let second = merge_span(first, s2, s1, false);\n",
            "    match opt_span(Option::Some(second), s1) {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { merge_span(x, s2, s1, true) },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = Span(lo: 2, hi: 9);\n",
            "    let b = Span(lo: 5, hi: 5);\n",
            "    print(combine(33, a, b));\n",
            "    if combine(true, b, a) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "record Span { lo: Int, hi: Int }\n",
            "fn merge_span_i(t: Int, a: Span, b: Span, use_a: Bool) -> Int {\n",
            "    let chosen = if use_a { a } else { b };\n",
            "    let p = chosen.lo + chosen.hi;\n",
            "    if p > 0 { t } else { t }\n",
            "}\n",
            "fn opt_span_i(o: Option<Int>, s: Span) -> Option<Int> {\n",
            "    let width = s.hi - s.lo;\n",
            "    if width > 0 { o } else { Option::None }\n",
            "}\n",
            "fn merge_span_b(t: Bool, a: Span, b: Span, use_a: Bool) -> Bool {\n",
            "    let chosen = if use_a { a } else { b };\n",
            "    let p = chosen.lo + chosen.hi;\n",
            "    if p > 0 { t } else { t }\n",
            "}\n",
            "fn opt_span_b(o: Option<Bool>, s: Span) -> Option<Bool> {\n",
            "    let width = s.hi - s.lo;\n",
            "    if width > 0 { o } else { Option::None }\n",
            "}\n",
            "fn combine_i(x: Int, s1: Span, s2: Span) -> Int {\n",
            "    let first = merge_span_i(x, s1, s2, true);\n",
            "    let second = merge_span_i(first, s2, s1, false);\n",
            "    match opt_span_i(Option::Some(second), s1) {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { merge_span_i(x, s2, s1, true) },\n",
            "    }\n",
            "}\n",
            "fn combine_b(x: Bool, s1: Span, s2: Span) -> Bool {\n",
            "    let first = merge_span_b(x, s1, s2, true);\n",
            "    let second = merge_span_b(first, s2, s1, false);\n",
            "    match opt_span_b(Option::Some(second), s1) {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { merge_span_b(x, s2, s1, true) },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = Span(lo: 2, hi: 9);\n",
            "    let b = Span(lo: 5, hi: 5);\n",
            "    print(combine_i(33, a, b));\n",
            "    if combine_b(true, b, a) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "33\n1\n",
    );
}
