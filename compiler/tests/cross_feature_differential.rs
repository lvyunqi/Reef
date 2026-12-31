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
        (
            "option_t_nested_if_and_early_return",
            concat!(
                "fn find<T: Copy>(v: Option<T>, b: Bool, fallback: T) -> T {\n",
                "    if b { return fallback; }\n",
                "    match v {\n",
                "        Option::Some(x) => { if true { x } else { return fallback; } },\n",
                "        Option::None => { let z = { fallback }; z },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(find(Option::Some(5), false, 9), find(Option::Some(5), true, 9), find(Option::None, false, 9));\n",
                "    print(find(Option::Some(true), false, false), find(Option::None, false, true));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn find_i(v: Option<Int>, b: Bool, fallback: Int) -> Int {\n",
                "    if b { return fallback; }\n",
                "    match v {\n",
                "        Option::Some(x) => { if true { x } else { return fallback; } },\n",
                "        Option::None => { let z = { fallback }; z },\n",
                "    }\n",
                "}\n",
                "fn find_b(v: Option<Bool>, b: Bool, fallback: Bool) -> Bool {\n",
                "    if b { return fallback; }\n",
                "    match v {\n",
                "        Option::Some(x) => { if true { x } else { return fallback; } },\n",
                "        Option::None => { let z = { fallback }; z },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(find_i(Option::Some(5), false, 9), find_i(Option::Some(5), true, 9), find_i(Option::None, false, 9));\n",
                "    print(find_b(Option::Some(true), false, false), find_b(Option::None, false, true));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "nested_match_if_blocks_and_discard_branches",
            concat!(
                "variant Tag { One(Int), Two, Three }\n",
                "fn classify<T: Copy>(t: Tag, x: T, flip: Bool) -> T {\n",
                "    let mut acc = 0;\n",
                "    match t {\n",
                "        Tag::One(n) => {\n",
                "            if n > 1 { acc = n; } else { acc = 1; }\n",
                "        },\n",
                "        Tag::Two => { if flip { acc = 2; } },\n",
                "        Tag::Three => { { print(acc); } },\n",
                "    }\n",
                "    if acc > 1 { print(acc); }\n",
                "    if flip { x } else { let y = if acc == 1 { x } else { return x; }; y }\n",
                "}\n",
                "fn main() {\n",
                "    print(classify(Tag::One(4), 7, true), classify(Tag::One(4), 7, false));\n",
                "    print(classify(Tag::Two, 8, true), classify(Tag::Three, 9, false));\n",
                "}\n",
            ).to_string(),
            concat!(
                "variant Tag { One(Int), Two, Three }\n",
                "fn classify_i(t: Tag, x: Int, flip: Bool) -> Int {\n",
                "    let mut acc = 0;\n",
                "    match t {\n",
                "        Tag::One(n) => {\n",
                "            if n > 1 { acc = n; } else { acc = 1; }\n",
                "        },\n",
                "        Tag::Two => { if flip { acc = 2; } },\n",
                "        Tag::Three => { { print(acc); } },\n",
                "    }\n",
                "    if acc > 1 { print(acc); }\n",
                "    if flip { x } else { let y = if acc == 1 { x } else { return x; }; y }\n",
                "}\n",
                "fn main() {\n",
                "    print(classify_i(Tag::One(4), 7, true), classify_i(Tag::One(4), 7, false));\n",
                "    print(classify_i(Tag::Two, 8, true), classify_i(Tag::Three, 9, false));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "generic_functions_calling_generic_functions",
            concat!(
                "fn inner<T: Copy>(a: T, b: T, take_first: Bool) -> T {\n",
                "    if take_first { a } else { b }\n",
                "}\n",
                "fn outer<U: Copy>(x: U, y: U, sel: Bool) -> U {\n",
                "    let first = inner(x, y, sel);\n",
                "    if sel { inner(first, y, true) } else { outer_helper(y, first) }\n",
                "}\n",
                "fn outer_helper<V: Copy>(v: V, alt: V) -> V {\n",
                "    inner(v, alt, false)\n",
                "}\n",
                "fn main() {\n",
                "    print(outer(3, 11, true), outer(3, 11, false));\n",
                "    print(outer(true, false, false), outer(false, true, true));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn inner_i(a: Int, b: Int, take_first: Bool) -> Int {\n",
                "    if take_first { a } else { b }\n",
                "}\n",
                "fn inner_b(a: Bool, b: Bool, take_first: Bool) -> Bool {\n",
                "    if take_first { a } else { b }\n",
                "}\n",
                "fn outer_i(x: Int, y: Int, sel: Bool) -> Int {\n",
                "    let first = inner_i(x, y, sel);\n",
                "    if sel { inner_i(first, y, true) } else { outer_helper_i(y, first) }\n",
                "}\n",
                "fn outer_b(x: Bool, y: Bool, sel: Bool) -> Bool {\n",
                "    let first = inner_b(x, y, sel);\n",
                "    if sel { inner_b(first, y, true) } else { outer_helper_b(y, first) }\n",
                "}\n",
                "fn outer_helper_i(v: Int, alt: Int) -> Int {\n",
                "    inner_i(v, alt, false)\n",
                "}\n",
                "fn outer_helper_b(v: Bool, alt: Bool) -> Bool {\n",
                "    inner_b(v, alt, false)\n",
                "}\n",
                "fn main() {\n",
                "    print(outer_i(3, 11, true), outer_i(3, 11, false));\n",
                "    print(outer_b(true, false, false), outer_b(false, true, true));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "unit_tail_if_without_else_and_mut_assignments",
            concat!(
                "fn walk<T: Copy>(x: T, n: Int, stop: Bool) -> T {\n",
                "    let mut i = 0;\n",
                "    let mut out = x;\n",
                "    while i < n {\n",
                "        i = i + 1;\n",
                "        if i == 2 { out = x; continue; }\n",
                "        if i > 4 && stop {\n",
                "            if i == 5 { break; }\n",
                "        }\n",
                "        out = walk_step(out);\n",
                "    }\n",
                "    out\n",
                "}\n",
                "fn walk_step<T: Copy>(v: T) -> T { v }\n",
                "fn main() {\n",
                "    print(walk(10, 6, true), walk(10, 6, false));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn walk_step(v: Int) -> Int { v }\n",
                "fn walk_i(x: Int, n: Int, stop: Bool) -> Int {\n",
                "    let mut i = 0;\n",
                "    let mut out = x;\n",
                "    while i < n {\n",
                "        i = i + 1;\n",
                "        if i == 2 { out = x; continue; }\n",
                "        if i > 4 && stop {\n",
                "            if i == 5 { break; }\n",
                "        }\n",
                "        out = walk_step(out);\n",
                "    }\n",
                "    out\n",
                "}\n",
                "fn main() {\n",
                "    print(walk_i(10, 6, true), walk_i(10, 6, false));\n",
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

#[test]
fn differential_composed_short_circuit_diverging_match_and_nested_loops() {
    require_linux!();
    let cases: Vec<(&str, String, String)> = vec![
        (
            "short_circuit_side_effect_order_with_generic_selector",
            concat!(
                "fn pick<T: Copy>(a: T, b: T, first: Bool) -> T { if first { a } else { b } }\n",
                "fn tap(n: Int, flag: Bool) -> Bool { print(n); flag }\n",
                "fn run(x: Int, first: Bool) -> Int {\n",
                "    let mut acc = 0;\n",
                "    if tap(x, false) && tap(x + 1, true) || tap(x + 2, first) {\n",
                "        acc = pick(1, 2, first);\n",
                "    }\n",
                "    if tap(x + 3, true) && (tap(x + 4, false) || tap(x + 5, first)) {\n",
                "        acc = acc + pick(10, 20, first);\n",
                "    }\n",
                "    acc\n",
                "}\n",
                "fn main() {\n",
                "    print(run(1, true));\n",
                "    print(run(10, false));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn pick_i(a: Int, b: Int, first: Bool) -> Int { if first { a } else { b } }\n",
                "fn tap(n: Int, flag: Bool) -> Bool { print(n); flag }\n",
                "fn run(x: Int, first: Bool) -> Int {\n",
                "    let mut acc = 0;\n",
                "    if tap(x, false) && tap(x + 1, true) || tap(x + 2, first) {\n",
                "        acc = pick_i(1, 2, first);\n",
                "    }\n",
                "    if tap(x + 3, true) && (tap(x + 4, false) || tap(x + 5, first)) {\n",
                "        acc = acc + pick_i(10, 20, first);\n",
                "    }\n",
                "    acc\n",
                "}\n",
                "fn main() {\n",
                "    print(run(1, true));\n",
                "    print(run(10, false));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "diverging_match_arms_in_generic_instantiations",
            concat!(
                "fn choose<T: Copy>(flag: Int, a: T, b: T) -> T {\n",
                "    match flag {\n",
                "        0 => { return a; },\n",
                "        1 => { loop { break; } { b } },\n",
                "        _ => { if flag < 0 { return b; } else { a } },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(choose(0, 11, 22), choose(1, 11, 22), choose(-2, 11, 22), choose(5, 11, 22));\n",
                "    print(choose(0, true, false), choose(3, true, false));\n",
                "}\n",
            ).to_string(),
            concat!(
                "fn choose_i(flag: Int, a: Int, b: Int) -> Int {\n",
                "    match flag {\n",
                "        0 => { return a; },\n",
                "        1 => { loop { break; } { b } },\n",
                "        _ => { if flag < 0 { return b; } else { a } },\n",
                "    }\n",
                "}\n",
                "fn choose_b(flag: Int, a: Bool, b: Bool) -> Bool {\n",
                "    match flag {\n",
                "        0 => { return a; },\n",
                "        1 => { loop { break; } { b } },\n",
                "        _ => { if flag < 0 { return b; } else { a } },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(choose_i(0, 11, 22), choose_i(1, 11, 22), choose_i(-2, 11, 22), choose_i(5, 11, 22));\n",
                "    print(choose_b(0, true, false), choose_b(3, true, false));\n",
                "}\n",
            ).to_string(),
        ),
        (
            "generic_option_and_user_variant_nested_matching",
            concat!(
                "variant BoxVal { Has(Int), Empty }\n",
                "fn describe<T: Copy>(opt: Option<T>, boxed: BoxVal, fallback: T) -> T {\n",
                "    let inner = match opt {\n",
                "        Option::Some(v) => { v },\n",
                "        Option::None => { return fallback; },\n",
                "    };\n",
                "    match boxed {\n",
                "        BoxVal::Has(n) => { if n > 0 { inner } else { fallback } },\n",
                "        BoxVal::Empty => { fallback },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(describe(Option::Some(7), BoxVal::Has(1), 99), describe(Option::None, BoxVal::Has(1), 88));\n",
                "    print(describe(Option::Some(7), BoxVal::Has(-3), 99), describe(Option::Some(7), BoxVal::Empty, 66));\n",
                "    print(describe(Option::Some(true), BoxVal::Has(1), false), describe(Option::None, BoxVal::Empty, true));\n",
                "}\n",
            ).to_string(),
            concat!(
                "variant BoxVal { Has(Int), Empty }\n",
                "fn describe_i(opt: Option<Int>, boxed: BoxVal, fallback: Int) -> Int {\n",
                "    let inner = match opt {\n",
                "        Option::Some(v) => { v },\n",
                "        Option::None => { return fallback; },\n",
                "    };\n",
                "    match boxed {\n",
                "        BoxVal::Has(n) => { if n > 0 { inner } else { fallback } },\n",
                "        BoxVal::Empty => { fallback },\n",
                "    }\n",
                "}\n",
                "fn describe_b(opt: Option<Bool>, boxed: BoxVal, fallback: Bool) -> Bool {\n",
                "    let inner = match opt {\n",
                "        Option::Some(v) => { v },\n",
                "        Option::None => { return fallback; },\n",
                "    };\n",
                "    match boxed {\n",
                "        BoxVal::Has(n) => { if n > 0 { inner } else { fallback } },\n",
                "        BoxVal::Empty => { fallback },\n",
                "    }\n",
                "}\n",
                "fn main() {\n",
                "    print(describe_i(Option::Some(7), BoxVal::Has(1), 99), describe_i(Option::None, BoxVal::Has(1), 88));\n",
                "    print(describe_i(Option::Some(7), BoxVal::Has(-3), 99), describe_i(Option::Some(7), BoxVal::Empty, 66));\n",
                "    print(describe_b(Option::Some(true), BoxVal::Has(1), false), describe_b(Option::None, BoxVal::Empty, true));\n",
                "}\n",
            ).to_string(),
        ),
    ];

    for (idx, (name, generic_src, manual_src)) in cases.iter().enumerate() {
        let g_run = build_and_run_timed(&format!("xc_{idx}_g"), generic_src);
        let m_run = build_and_run_timed(&format!("xc_{idx}_m"), manual_src);
        assert_eq!(g_run.status, 0, "{name} generic failed: {}", g_run.err());
        assert_eq!(m_run.status, 0, "{name} manual failed: {}", m_run.err());
        assert_eq!(
            (g_run.status, g_run.out(), g_run.err()),
            (m_run.status, m_run.out(), m_run.err()),
            "{name}: generic and handwritten specializations diverged"
        );
    }
}

#[test]
fn nested_loops_short_circuit_and_discard_compose_natively() {
    require_linux!();
    let body = concat!(
        "fn probe(n: Int, stop: Bool) -> Bool {\n",
        "    if stop && n == 2 { return false; }\n",
        "    n % 2 == 0\n",
        "}\n",
        "fn outer(n: Int, stop: Bool) -> Int {\n",
        "    let mut sum = 0;\n",
        "    let mut i = 0;\n",
        "    while i < n {\n",
        "        i = i + 1;\n",
        "        let mut j = 0;\n",
        "        while j < 5 {\n",
        "            j = j + 1;\n",
        "            if probe(j, stop) { continue; }\n",
        "            if j == 4 { break; }\n",
        "            sum = sum + keep(j) + i;\n",
        "        }\n",
        "        if i == 3 { break; }\n",
        "    }\n",
        "    sum\n",
        "}\n",
    );
    let generic_src = format!(
        "fn keep<T: Copy>(v: T) -> T {{ v }}\n{body}fn main() {{\n    print(outer(4, true));\n    print(outer(4, false));\n}}\n"
    );
    let manual_src = format!(
        "fn keep(v: Int) -> Int {{ v }}\n{body}fn main() {{\n    print(outer(4, true));\n    print(outer(4, false));\n}}\n"
    );
    let g_run = build_and_run_timed("nest_loop_g", &generic_src);
    let m_run = build_and_run_timed("nest_loop_m", &manual_src);
    assert_eq!(g_run.status, 0, "generic failed: {}", g_run.err());
    assert_eq!(
        (g_run.status, g_run.out(), g_run.err()),
        (m_run.status, m_run.out(), m_run.err()),
        "nested loop generic and handwritten monomorphic diverged"
    );

    // For outer(4, true): j=4 continues (j remains 4 so `j < 5` runs j=5 once),
    // adding (j+i) for j=1,2,3,5 gives 15 + 19 + 23 = 57 before i==3 breaks.
    // For outer(4, false): probe(j, false) skips j=2 and j=4; j=4's continue
    // enters the j=5 iteration (since j is still 4 < 5), adding j=1,3,5:
    // (2+4+6) + (3+5+7) + (4+6+8) = 12 + 15 + 18 = 45.
    assert_eq!(g_run.out(), "57\n45\n");
}

#[test]
fn result_question_propagation_with_generic_copy_executes_natively() {
    require_linux!();
    // Strictly isomorphic function bodies: generic uses `pick`/`solve` with `T`,
    // handwritten monomorphic specializations use `pick_i`/`solve_i` (Int) and
    // `pick_b`/`solve_b` (Bool) with identical bodies modulo the concrete type.
    // Concrete `Result<Int, ParseError>` values flow through `?` inside generic
    // instances and through `chain_int`, with `Err` early-return paths reaching
    // the `match` on the consuming side for both error cases.
    let generic_src = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit, OutOfRange }
fn first_ok(flag: Bool) -> Result<Int, ParseError> {
    if flag { Result::Ok(11) } else { Result::Err(ParseError::InvalidDigit) }
}
fn second_ok(flag: Bool) -> Result<Int, ParseError> {
    if flag { Result::Ok(13) } else { Result::Err(ParseError::OutOfRange) }
}
fn chain_int(fa: Bool, fb: Bool) -> Result<Int, ParseError> {
    let a = first_ok(fa)?;
    let b = second_ok(fb)?;
    Result::Ok(a + b)
}
fn pick<T: Copy>(a: T, b: T, first: Bool) -> T { if first { a } else { b } }
fn solve<T: Copy>(x: T, y: T, first: Bool, p: Point, fa: Bool, fb: Bool) -> Result<Int, ParseError> {
    let chosen = pick(x, y, first);
    let bonus = match Option::Some(chosen) {
        Option::Some(inner_v) => { p.y },
        Option::None => { 0 },
    };
    let m = first_ok(fa)?;
    let n = second_ok(fb)?;
    if m + n > 20 && fb {
        Result::Ok(m * n + p.x + bonus + 1)
    } else {
        Result::Ok(m + n + p.x + bonus)
    }
}
fn main() {
    let p = Point(x: 3, y: 4);
    match solve(1, 2, true, p, true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve(1, 2, false, p, true, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve(5, 6, true, p, false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve(true, false, true, Point(x: 2, y: 5), true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve(false, true, false, Point(x: 2, y: 5), false, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(true, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
}
"#;
    let manual_src = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit, OutOfRange }
fn first_ok(flag: Bool) -> Result<Int, ParseError> {
    if flag { Result::Ok(11) } else { Result::Err(ParseError::InvalidDigit) }
}
fn second_ok(flag: Bool) -> Result<Int, ParseError> {
    if flag { Result::Ok(13) } else { Result::Err(ParseError::OutOfRange) }
}
fn chain_int(fa: Bool, fb: Bool) -> Result<Int, ParseError> {
    let a = first_ok(fa)?;
    let b = second_ok(fb)?;
    Result::Ok(a + b)
}
fn pick_i(a: Int, b: Int, first: Bool) -> Int { if first { a } else { b } }
fn solve_i(x: Int, y: Int, first: Bool, p: Point, fa: Bool, fb: Bool) -> Result<Int, ParseError> {
    let chosen = pick_i(x, y, first);
    let bonus = match Option::Some(chosen) {
        Option::Some(inner_v) => { p.y },
        Option::None => { 0 },
    };
    let m = first_ok(fa)?;
    let n = second_ok(fb)?;
    if m + n > 20 && fb {
        Result::Ok(m * n + p.x + bonus + 1)
    } else {
        Result::Ok(m + n + p.x + bonus)
    }
}
fn pick_b(a: Bool, b: Bool, first: Bool) -> Bool { if first { a } else { b } }
fn solve_b(x: Bool, y: Bool, first: Bool, p: Point, fa: Bool, fb: Bool) -> Result<Int, ParseError> {
    let chosen = pick_b(x, y, first);
    let bonus = match Option::Some(chosen) {
        Option::Some(inner_v) => { p.y },
        Option::None => { 0 },
    };
    let m = first_ok(fa)?;
    let n = second_ok(fb)?;
    if m + n > 20 && fb {
        Result::Ok(m * n + p.x + bonus + 1)
    } else {
        Result::Ok(m + n + p.x + bonus)
    }
}
fn main() {
    let p = Point(x: 3, y: 4);
    match solve_i(1, 2, true, p, true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve_i(1, 2, false, p, true, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve_i(5, 6, true, p, false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve_b(true, false, true, Point(x: 2, y: 5), true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match solve_b(false, true, false, Point(x: 2, y: 5), false, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
    match chain_int(true, false) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                ParseError::InvalidDigit => { print(-1); },
                ParseError::OutOfRange => { print(-2); },
            }
        }
    }
}
"#;
    let g_run = build_and_run_timed("q_prop_g", generic_src);
    let m_run = build_and_run_timed("q_prop_m", manual_src);
    assert_eq!(g_run.status, 0, "generic failed: {}", g_run.err());
    assert_eq!(m_run.status, 0, "manual failed: {}", m_run.err());
    assert_eq!(
        (g_run.status, g_run.out(), g_run.err()),
        (m_run.status, m_run.out(), m_run.err()),
        "generic and handwritten specializations diverged"
    );
    // Expected values:
    // solve(1,2,true,(3,4),true,true): m=11,n=13, m+n=24>20 && fb -> 143+3+4+1 = 151.
    // solve(..., fa=true, fb=false): second_ok(false)=Err(OutOfRange) -> -2.
    // solve(..., fa=false): first_ok(false)=Err(InvalidDigit) -> -1.
    // Bool specialization (p=(2,5), true): 143+2+5+1 = 151.
    // chain_int(true,true)=11+13=24; chain_int(false,true)=-1; chain_int(true,false)=-2.
    assert_eq!(g_run.out(), "151\n-2\n-1\n151\n-1\n24\n-1\n-2\n");
}
