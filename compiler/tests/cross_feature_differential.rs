//! Cross-feature differential and machine-code execution tests: compare
//! generic `T: Copy` programs against handwritten monomorphic equivalents
//! under identical inputs, and verify composed cross-feature behavior natively.
//!
//! Linux x86-64 only, matching `e2e.rs`.

#[path = "support/mod.rs"]
mod support;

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

/// Compiles `source` to a native executable and runs it with a 5-second timeout.
fn build_and_run_timed(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let file_name = format!("{tag}.rf");
    let input = dir.join(&file_name);
    fs::write(&input, source).expect("write source");
    let exe_name = tag.to_string();
    let built = reef(
        &dir,
        &[
            "build",
            input.to_str().unwrap(),
            "--edition=m2",
            "-o",
            &exe_name,
        ],
    );
    assert_eq!(built.status, 0, "{tag} build failed: {}", built.err());
    run_program_with_timeout(&dir.join(&exe_name), std::time::Duration::from_secs(5))
        .unwrap_or_else(|| panic!("{tag} did not terminate within 5s"))
}

use std::fs;

#[test]
fn differential_generic_copy_vs_handwritten_specializations_match_natively() {
    require_linux!();
    // Pairs of (generic program, handwritten monomorphic program) with identical
    // main bodies modulo function names. Every case exercises combinations of
    // Copy bounds, Option<T>, variants, records, branches, short-circuit and loops.
    let cases: Vec<(&str, String, String)> = vec![
        (
            "id_scalars",
            concat!(
                "fn id<T: Copy>(x: T) -> T { x }\n",
                "fn main() {\n",
                "    print(id(0), id(-7), id(2147483647), id(true), id(false));\n",
                "    let a = if true { id(11) } else { 0 };\n",
                "    print(a);\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn id_i(x: Int) -> Int { x }\n",
                "fn id_b(x: Bool) -> Bool { x }\n",
                "fn main() {\n",
                "    print(id_i(0), id_i(-7), id_i(2147483647), id_b(true), id_b(false));\n",
                "    let a = if true { id_i(11) } else { 0 };\n",
                "    print(a);\n",
                "}\n",
            ).to_string(),
        ),
        (
            "option_some_none",
            concat!(
                "fn first_or<T: Copy>(v: Option<T>, d: T) -> T {\n",
                "    match v { Option::Some(x) => { x }, Option::None => { d } }\n",
                "}\n",
                "fn main() {\n",
                "    print(first_or(Option::None, 42), first_or(Option::Some(7), 42));\n",
                "    print(first_or(Option::None, true), first_or(Option::Some(false), true));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn first_or_i(v: Option<Int>, d: Int) -> Int {\n",
                "    match v { Option::Some(x) => { x }, Option::None => { d } }\n",
                "}\n",
                "fn first_or_b(v: Option<Bool>, d: Bool) -> Bool {\n",
                "    match v { Option::Some(x) => { x }, Option::None => { d } }\n",
                "}\n",
                "fn main() {\n",
                "    print(first_or_i(Option::None, 42), first_or_i(Option::Some(7), 42));\n",
                "    print(first_or_b(Option::None, true), first_or_b(Option::Some(false), true));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "record_variant_copy",
            concat!(
                "record Point { x: Int, y: Int }\n",
                "variant Shape { Circle(Int), Unit }\n",
                "fn pass<T: Copy>(v: T) -> T { v }\n",
                "fn area2(p: Point) -> Int { p.x * p.y }\n",
                "fn main() {\n",
                "    let raw = Point(x: 3, y: 4);\n",
                "    let p = pass(raw);\n",
                "    print(area2(pass(p)));\n",
                "    match pass(Shape::Circle(5)) {\n",
                "        Shape::Circle(n) => { print(n); },\n",
                "        Shape::Unit => { print(0); },\n",
                "    }\n",
                "}\n",
            ).to_string(),
            concat!(
                "record Point { x: Int, y: Int }\n",
                "variant Shape { Circle(Int), Unit }\n",
                "fn pass_p(v: Point) -> Point { v }\n",
                "fn pass_s(v: Shape) -> Shape { v }\n",
                "fn area2(p: Point) -> Int { p.x * p.y }\n",
                "fn main() {\n",
                "    let raw = Point(x: 3, y: 4);\n",
                "    let p = pass_p(raw);\n",
                "    print(area2(pass_p(p)));\n",
                "    match pass_s(Shape::Circle(5)) {\n",
                "        Shape::Circle(n) => { print(n); },\n",
                "        Shape::Unit => { print(0); },\n",
                "    }\n",
                "}\n",
            ).to_string(),
        ),
        (
            "loops_and_short_circuit",
            concat!(
                "fn pick<T: Copy>(a: T, b: T, c: Bool) -> T {\n",
                "    let mut n = 0;\n",
                "    let mut out = a;\n",
                "    loop {\n",
                "        n = n + 1;\n",
                "        if (n > 3) && c { out = b; break; }\n",
                "        if n >= 6 { break; }\n",
                "        if n == 2 || !c { continue; }\n",
                "        out = a;\n",
                "    }\n",
                "    out\n",
                "}\n",
                "fn main() {\n",
                "    print(pick(1, 9, true), pick(1, 9, false));\n",
                "    print(pick(true, false, false), pick(true, false, true));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn pick_i(a: Int, b: Int, c: Bool) -> Int {\n",
                "    let mut n = 0;\n",
                "    let mut out = a;\n",
                "    loop {\n",
                "        n = n + 1;\n",
                "        if (n > 3) && c { out = b; break; }\n",
                "        if n >= 6 { break; }\n",
                "        if n == 2 || !c { continue; }\n",
                "        out = a;\n",
                "    }\n",
                "    out\n",
                "}\n",
                "fn pick_b(a: Bool, b: Bool, c: Bool) -> Bool {\n",
                "    let mut n = 0;\n",
                "    let mut out = a;\n",
                "    loop {\n",
                "        n = n + 1;\n",
                "        if (n > 3) && c { out = b; break; }\n",
                "        if n >= 6 { break; }\n",
                "        if n == 2 || !c { continue; }\n",
                "        out = a;\n",
                "    }\n",
                "    out\n",
                "}\n",
                "fn main() {\n",
                "    print(pick_i(1, 9, true), pick_i(1, 9, false));\n",
                "    print(pick_b(true, false, false), pick_b(true, false, true));\n",
                "}\n",
            ).to_string(),
        ),
    ];

    for (idx, (name, generic_src, manual_src)) in cases.iter().enumerate() {
        let g_run = build_and_run_timed(&format!("dg_{idx}_g"), generic_src);
        let m_run = build_and_run_timed(&format!("dg_{idx}_m"), manual_src);
        assert_eq!(g_run.status, 0, "{name} generic failed: {}", g_run.err());
        assert_eq!(
            (g_run.status, g_run.out(), g_run.err()),
            (m_run.status, m_run.out(), m_run.err()),
            "{name}: generic and handwritten specializations diverged"
        );
    }
}

#[test]
fn cross_feature_composition_propagate_match_and_diverging_tails_execute_natively() {
    require_linux!();
    // Combines PR A (diverging tail, short-circuit loop exit) and PR B/C
    // (generic match bindings, None inference, ? propagation) in one program.
    let src = concat!(
        "variant MyErr { Code(Int), Empty }\n",
        "fn parse(ok: Bool) -> Result<Int, MyErr> {\n",
        "    if ok { Result::Ok(20) } else { Result::Err(MyErr::Code(3)) }\n",
        "}\n",
        "fn twice_or<T: Copy>(v: Option<T>, f: T) -> T {\n",
        "    match v { Option::Some(x) => { x }, Option::None => { f } }\n",
        "}\n",
        "fn compute(flag: Bool) -> Result<Int, MyErr> {\n",
        "    let a = parse(flag)?;\n",
        "    let b = twice_or(Option::None, a);\n",
        "    if b > 10 { Result::Ok(b + 2) } else { Result::Err(MyErr::Empty) }\n",
        "}\n",
        "fn probe(stop: Bool) -> Int {\n",
        "    let mut steps = 0;\n",
        "    loop {\n",
        "        steps = steps + 1;\n",
        "        let r = (if stop { break; } else { false }) || true;\n",
        "        if r && (steps >= 2) { break; }\n",
        "    }\n",
        "    steps\n",
        "}\n",
        "fn main() {\n",
        "    match compute(true) {\n",
        "        Result::Ok(v) => { print(v); },\n",
        "        Result::Err(e) => { match e { MyErr::Code(c) => { print(c); }, MyErr::Empty => { print(-1); } } },\n",
        "    }\n",
        "    match compute(false) {\n",
        "        Result::Ok(v) => { print(v); },\n",
        "        Result::Err(e) => { match e { MyErr::Code(c) => { print(c); }, MyErr::Empty => { print(-1); } } },\n",
        "    }\n",
        "    print(probe(true), probe(false));\n",
        "}\n",
    );
    let run = build_and_run_timed("m2_cross_compose", src);
    assert_eq!(run.status, 0, "run failed: {}", run.err());
    assert_eq!(run.out(), "22\n3\n12\n");
    assert_eq!(run.err(), "");
}
