//! Native AOT differential tests for generic templates instantiated with
//! multi-field records and multi-payload variants (including nested Option
//! shapes), loop-carried mutable `T` state, short-circuit/diverging control
//! flow, and `Result` propagation with exact side-effect ordering.
//!
//! Linux x86-64 only, matching `e2e.rs`.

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
fn nested_records_as_t_and_option_of_option_of_t_execute_natively() {
    require_linux!();
    // Box3 has 4 Int fields (32 bytes) and 1 nested Point field; Point holds
    // 3 Int fields (size not a power of two). With T = Point, T itself is a
    // 24-byte aggregate and Option<T> / Option<Option<T>> carry non-trivial
    // padding and tag alignment; Box3 contains Point by value.
    let common = concat!(
        "record Point { x: Int, y: Int, z: Int }\n",
        "record Box3 { a: Int, p: Point, b: Int }\n",
        "fn box_score(bx: Box3) -> Int { bx.a + bx.p.x + bx.p.y + bx.p.z + bx.b }\n",
    );
    let generic_tail = concat!(
        "fn id_t<T: Copy>(v: T) -> T { v }\n",
        "fn first_opt<T: Copy>(o: Option<T>, d: T) -> T {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn outer_sel<T: Copy>(b: Bool, oo: Option<Option<T>>, fallback: T) -> T {\n",
        "    let inner = if b { oo } else { Option::Some(Option::Some(fallback)) };\n",
        "    match inner {\n",
        "        Option::Some(mid) => { first_opt(mid, fallback) },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let p1 = Point(x: 1, y: 2, z: 3);\n",
        "    let p2 = Point(x: 10, y: 20, z: 30);\n",
        "    let pp = id_t(p1);\n",
        "    print(pp.x); print(pp.y); print(pp.z);\n",
        "    let pp2 = first_opt(Option::Some(p2), p1);\n",
        "    print(pp2.x + pp2.y + pp2.z);\n",
        "    let r1 = outer_sel(false, Option::Some(Option::Some(p1)), p2);\n",
        "    print(r1.x); print(r1.z);\n",
        "    let r2 = outer_sel(true, Option::Some(Option::None), p2);\n",
        "    print(r2.y);\n",
        "    let bx = Box3(a: 100, p: id_t(p2), b: 7);\n",
        "    print(box_score(id_t(bx)));\n",
        "    let bx2 = first_opt(Option::None, bx);\n",
        "    print(box_score(bx2));\n",
        "    let po: Option<Option<Box3>> = Option::Some(Option::Some(bx));\n",
        "    let chosen = outer_sel(true, po, Box3(a: 0, p: Point(x: 0, y: 0, z: 0), b: 0));\n",
        "    print(box_score(chosen));\n",
        "}\n",
    );
    let manual_tail = concat!(
        "fn id_t_p(v: Point) -> Point { v }\n",
        "fn id_t_b(v: Box3) -> Box3 { v }\n",
        "fn first_opt_p(o: Option<Point>, d: Point) -> Point {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn first_opt_b(o: Option<Box3>, d: Box3) -> Box3 {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn outer_sel_p(b: Bool, oo: Option<Option<Point>>, fallback: Point) -> Point {\n",
        "    let inner = if b { oo } else { Option::Some(Option::Some(fallback)) };\n",
        "    match inner {\n",
        "        Option::Some(mid) => { first_opt_p(mid, fallback) },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn outer_sel_b(b: Bool, oo: Option<Option<Box3>>, fallback: Box3) -> Box3 {\n",
        "    let inner = if b { oo } else { Option::Some(Option::Some(fallback)) };\n",
        "    match inner {\n",
        "        Option::Some(mid) => { first_opt_b(mid, fallback) },\n",
        "        Option::None => { fallback },\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let p1 = Point(x: 1, y: 2, z: 3);\n",
        "    let p2 = Point(x: 10, y: 20, z: 30);\n",
        "    let pp = id_t_p(p1);\n",
        "    print(pp.x); print(pp.y); print(pp.z);\n",
        "    let pp2 = first_opt_p(Option::Some(p2), p1);\n",
        "    print(pp2.x + pp2.y + pp2.z);\n",
        "    let r1 = outer_sel_p(false, Option::Some(Option::Some(p1)), p2);\n",
        "    print(r1.x); print(r1.z);\n",
        "    let r2 = outer_sel_p(true, Option::Some(Option::None), p2);\n",
        "    print(r2.y);\n",
        "    let bx = Box3(a: 100, p: id_t_p(p2), b: 7);\n",
        "    print(box_score(id_t_b(bx)));\n",
        "    let bx2 = first_opt_b(Option::None, bx);\n",
        "    print(box_score(bx2));\n",
        "    let po: Option<Option<Box3>> = Option::Some(Option::Some(bx));\n",
        "    let chosen = outer_sel_b(true, po, Box3(a: 0, p: Point(x: 0, y: 0, z: 0), b: 0));\n",
        "    print(box_score(chosen));\n",
        "}\n",
    );
    assert_generic_matches_manual(
        "agg_opt_t",
        &format!("{common}{generic_tail}"),
        &format!("{common}{manual_tail}"),
        concat!("1\n2\n3\n60\n10\n30\n20\n167\n167\n167\n"),
    );
}

#[test]
fn multi_payload_variant_as_t_loop_state_and_branch_unwind_match_natively() {
    require_linux!();
    let common = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant Shape { Dot, Size(Int), Rect(Point), Flag(Bool) }\n",
        "fn shape_code(s: Shape) -> Int {\n",
        "    match s {\n",
        "        Shape::Dot => { 1 },\n",
        "        Shape::Size(n) => { 10 + n },\n",
        "        Shape::Rect(p) => { 100 + p.x * 10 + p.y },\n",
        "        Shape::Flag(f) => { if f { 500 } else { 400 } },\n",
        "    }\n",
        "}\n",
    );
    let generic_tail = concat!(
        "fn id_t<T: Copy>(v: T) -> T { v }\n",
        "fn step<T: Copy>(cur: T, nxt: T, keep: Bool) -> T {\n",
        "    if keep { cur } else { nxt }\n",
        "}\n",
        "fn run_acc<T: Copy>(start: T, next: T, rounds: Int, mode: Bool) -> T {\n",
        "    let mut cur = start;\n",
        "    let mut i = 0;\n",
        "    while i < rounds {\n",
        "        i = i + 1;\n",
        "        let pick = i % 2 == 0;\n",
        "        if pick && mode {\n",
        "            cur = step(cur, next, true);\n",
        "            continue;\n",
        "        }\n",
        "        cur = id_t(if i == 2 { cur } else { next });\n",
        "    }\n",
        "    cur\n",
        "}\n",
        "fn main() {\n",
        "    let a = Shape::Size(5);\n",
        "    let b = Shape::Rect(Point(x: 3, y: 4));\n",
        "    print(shape_code(run_acc(a, b, 3, true)));\n",
        "    print(shape_code(run_acc(a, b, 4, true)));\n",
        "    print(shape_code(run_acc(a, b, 4, false)));\n",
        "    print(shape_code(run_acc(Shape::Dot, Shape::Flag(true), 2, false)));\n",
        "    let x = run_acc(100, 7, 5, true);\n",
        "    print(x);\n",
        "    let y = run_acc(100, 7, 4, true);\n",
        "    print(y);\n",
        "    let t1 = run_acc(true, false, 3, true);\n",
        "    print(t1);\n",
        "}\n",
    );
    let manual_tail = concat!(
        "fn id_s(v: Shape) -> Shape { v }\n",
        "fn id_i(v: Int) -> Int { v }\n",
        "fn id_b(v: Bool) -> Bool { v }\n",
        "fn step_s(cur: Shape, nxt: Shape, keep: Bool) -> Shape { if keep { cur } else { nxt } }\n",
        "fn step_i(cur: Int, nxt: Int, keep: Bool) -> Int { if keep { cur } else { nxt } }\n",
        "fn run_acc_s(start: Shape, next: Shape, rounds: Int, mode: Bool) -> Shape {\n",
        "    let mut cur = start;\n",
        "    let mut i = 0;\n",
        "    while i < rounds {\n",
        "        i = i + 1;\n",
        "        let pick = i % 2 == 0;\n",
        "        if pick && mode {\n",
        "            cur = step_s(cur, next, true);\n",
        "            continue;\n",
        "        }\n",
        "        cur = id_s(if i == 2 { cur } else { next });\n",
        "    }\n",
        "    cur\n",
        "}\n",
        "fn run_acc_i(start: Int, next: Int, rounds: Int, mode: Bool) -> Int {\n",
        "    let mut cur = start;\n",
        "    let mut i = 0;\n",
        "    while i < rounds {\n",
        "        i = i + 1;\n",
        "        let pick = i % 2 == 0;\n",
        "        if pick && mode {\n",
        "            cur = step_i(cur, next, true);\n",
        "            continue;\n",
        "        }\n",
        "        cur = id_i(if i == 2 { cur } else { next });\n",
        "    }\n",
        "    cur\n",
        "}\n",
        "fn run_acc_b(start: Bool, next: Bool, rounds: Int, mode: Bool) -> Bool {\n",
        "    let mut cur = start;\n",
        "    let mut i = 0;\n",
        "    while i < rounds {\n",
        "        i = i + 1;\n",
        "        let pick = i % 2 == 0;\n",
        "        if pick && mode {\n",
        "            cur = if keep_bool(cur) { cur } else { next };\n",
        "            continue;\n",
        "        }\n",
        "        cur = id_b(if i == 2 { cur } else { next });\n",
        "    }\n",
        "    cur\n",
        "}\n",
        "fn keep_bool(v: Bool) -> Bool { v }\n",
        "fn main() {\n",
        "    let a = Shape::Size(5);\n",
        "    let b = Shape::Rect(Point(x: 3, y: 4));\n",
        "    print(shape_code(run_acc_s(a, b, 3, true)));\n",
        "    print(shape_code(run_acc_s(a, b, 4, true)));\n",
        "    print(shape_code(run_acc_s(a, b, 4, false)));\n",
        "    print(shape_code(run_acc_s(Shape::Dot, Shape::Flag(true), 2, false)));\n",
        "    let x = run_acc_i(100, 7, 5, true);\n",
        "    print(x);\n",
        "    let y = run_acc_i(100, 7, 4, true);\n",
        "    print(y);\n",
        "    let t1 = run_acc_b(true, false, 3, true);\n",
        "    print(t1);\n",
        "}\n",
    );
    assert_generic_matches_manual(
        "var_loop_t",
        &format!("{common}{generic_tail}"),
        &format!("{common}{manual_tail}"),
        "134\n134\n15\n15\n100\n100\ntrue\n",
    );
}

#[test]
fn result_propagation_and_diverging_branches_with_generic_values_preserve_side_effects() {
    require_linux!();
    let common = concat!(
        "record Box2 { w: Int, h: Int }\n",
        "variant ParseError { InvalidDigit, Overflow(Int) }\n",
        "fn parse_ok(n: Int) -> Result<Int, ParseError> { Result::Ok(n) }\n",
        "fn parse_err(c: Int) -> Result<Int, ParseError> { Result::Err(ParseError::Overflow(c)) }\n",
        "fn probe(n: Int) -> Int { print(900 + n); n }\n",
    );
    let generic_tail = concat!(
        "fn choose<T: Copy>(a: T, b: T, first: Bool) -> T {\n",
        "    if first { a } else { b }\n",
        "}\n",
        "fn chain_g<T: Copy>(x: T, y: T, ok1: Bool, ok2: Bool) -> Result<T, ParseError> {\n",
        "    let a = if ok1 { parse_ok(probe(1)) } else { parse_err(11) };\n",
        "    let first_v = match a { Result::Ok(v) => { v }, Result::Err(e) => { return Result::Err(e); } };\n",
        "    let b = if ok2 { parse_ok(probe(2)) } else { parse_err(22) };\n",
        "    let second_v = b?;\n",
        "    let picked = choose(x, y, ok1);\n",
        "    let _sum = first_v + second_v;\n",
        "    Result::Ok(picked)\n",
        "}\n",
        "fn report<T: Copy>(r: Result<T, ParseError>, p: Box2) {\n",
        "    match r {\n",
        "        Result::Ok(v) => { print(1000); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { print(3000); },\n",
        "                ParseError::Overflow(code) => { print(4000 + code); },\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn area(bx: Box2) -> Int { bx.w * bx.h }\n",
        "fn main() {\n",
        "    let p = Box2(w: 3, h: 4);\n",
        "    report(chain_g(p, Box2(w: 9, h: 9), true, true), p);\n",
        "    report(chain_g(p, Box2(w: 9, h: 9), false, true), p);\n",
        "    report(chain_g(p, Box2(w: 9, h: 9), true, false), p);\n",
        "    let r_i: Result<Int, ParseError> = chain_g(5, 6, true, false);\n",
        "    report(r_i, p);\n",
        "    let keep_area = choose(area(p), 0, true);\n",
        "    print(keep_area);\n",
        "}\n",
    );
    let manual_tail = concat!(
        "fn choose_bx(a: Box2, b: Box2, first: Bool) -> Box2 { if first { a } else { b } }\n",
        "fn choose_i(a: Int, b: Int, first: Bool) -> Int { if first { a } else { b } }\n",
        "fn chain_bx(x: Box2, y: Box2, ok1: Bool, ok2: Bool) -> Result<Box2, ParseError> {\n",
        "    let a = if ok1 { parse_ok(probe(1)) } else { parse_err(11) };\n",
        "    let first_v = match a { Result::Ok(v) => { v }, Result::Err(e) => { return Result::Err(e); } };\n",
        "    let b = if ok2 { parse_ok(probe(2)) } else { parse_err(22) };\n",
        "    let second_v = b?;\n",
        "    let picked = choose_bx(x, y, ok1);\n",
        "    let _sum = first_v + second_v;\n",
        "    Result::Ok(picked)\n",
        "}\n",
        "fn chain_i(x: Int, y: Int, ok1: Bool, ok2: Bool) -> Result<Int, ParseError> {\n",
        "    let a = if ok1 { parse_ok(probe(1)) } else { parse_err(11) };\n",
        "    let first_v = match a { Result::Ok(v) => { v }, Result::Err(e) => { return Result::Err(e); } };\n",
        "    let b = if ok2 { parse_ok(probe(2)) } else { parse_err(22) };\n",
        "    let second_v = b?;\n",
        "    let picked = choose_i(x, y, ok1);\n",
        "    let _sum = first_v + second_v;\n",
        "    Result::Ok(picked)\n",
        "}\n",
        "fn report_bx(r: Result<Box2, ParseError>) {\n",
        "    match r {\n",
        "        Result::Ok(v) => { print(1000); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { print(3000); },\n",
        "                ParseError::Overflow(code) => { print(4000 + code); },\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn report_i(r: Result<Int, ParseError>) {\n",
        "    match r {\n",
        "        Result::Ok(v) => { print(1000); },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { print(3000); },\n",
        "                ParseError::Overflow(code) => { print(4000 + code); },\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn area(bx: Box2) -> Int { bx.w * bx.h }\n",
        "fn main() {\n",
        "    let p = Box2(w: 3, h: 4);\n",
        "    report_bx(chain_bx(p, Box2(w: 9, h: 9), true, true));\n",
        "    report_bx(chain_bx(p, Box2(w: 9, h: 9), false, true));\n",
        "    report_bx(chain_bx(p, Box2(w: 9, h: 9), true, false));\n",
        "    let r_i: Result<Int, ParseError> = chain_i(5, 6, true, false);\n",
        "    report_i(r_i);\n",
        "    let keep_area = choose_i(area(p), 0, true);\n",
        "    print(keep_area);\n",
        "}\n",
    );
    assert_generic_matches_manual(
        "res_eff_t",
        &format!("{common}{generic_tail}"),
        &format!("{common}{manual_tail}"),
        concat!(
            "901\n902\n1000\n",
            "4011\n",
            "901\n4022\n",
            "901\n4022\n",
            "12\n",
        ),
    );
}
