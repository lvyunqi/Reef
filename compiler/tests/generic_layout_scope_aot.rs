//! Native AOT differential tests for generic specializations whose layouts
//! or binding slots differ sharply between `T` instantiations: `T` bound to an
//! `Option` type itself (nested `Option<Option<...>>` tags), inner-block and
//! `match`-binding shadowing of outer locals with aggregate `T` values, `Result`
//! forwarding through value `if`/`match`/block tails, and diverging control flow
//! inside short-circuit operands of loop-carrying generic functions.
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
fn t_instantiated_as_option_executes_natively() {
    require_linux!();
    // When `T = Option<Int>` or `T = Option<Point>`, `choose_or` takes two
    // `Option<...>` arguments and `first_opt` takes `Option<Option<...>>` as
    // its first parameter. Outer and inner `Option` tags and payload buffers
    // must stay independent across generic instantiation and call frames.
    assert_generic_matches_manual(
        "t_is_opt",
        &concat!(
            "record Point { x: Int, y: Int }\n"
            "fn pt_val(p: Point) -> Int { p.x * 10 + p.y }\n"
            "fn opt_i_tag(o: Option<Int>) -> Int { match o { Option::Some(v) => { v + 100 }, Option::None => { -1 } } }\n"
            "fn opt_p_tag(o: Option<Point>) -> Int { match o { Option::Some(v) => { pt_val(v) + 1000 }, Option::None => { -2 } } }\n"
            "fn choose_or<T: Copy>(a: T, b: T, first: Bool) -> T {\n"
            "    if first { a } else { b }\n"
            "}\n"
            "fn first_opt<T: Copy>(ot: Option<T>, dt: T) -> T {\n"
            "    match ot { Option::Some(v) => { v }, Option::None => { dt } }\n"
            "}\n"
            "fn main() {\n"
            "    let n0: Option<Int> = Option::None;\n"
            "    let n7: Option<Int> = Option::Some(7);\n"
            "    print(opt_i_tag(choose_or(n0, n7, true)));\n"
            "    print(opt_i_tag(choose_or(n0, n7, false)));\n"
            "    print(opt_i_tag(first_opt(Option::Some(n7), n0)));\n"
            "    print(opt_i_tag(first_opt(Option::None, n7)));\n"
            "    let nn0: Option<Int> = Option::None;\n"
            "    print(opt_i_tag(first_opt(Option::Some(nn0), n7)));\n"
            "    let p0: Option<Point> = Option::None;\n"
            "    let p1: Option<Point> = Option::Some(Point(x: 3, y: 4));\n"
            "    print(opt_p_tag(choose_or(p0, p1, true)));\n"
            "    print(opt_p_tag(choose_or(p0, p1, false)));\n"
            "    let p8: Option<Point> = Option::Some(Point(x: 8, y: 9));\n"
            "    print(opt_p_tag(first_opt(Option::Some(p1), p8)));\n"
            "    print(opt_p_tag(first_opt(Option::None, p8)));\n"
            "}\n"
        ),
        &concat!(
            "record Point { x: Int, y: Int }\n"
            "fn pt_val(p: Point) -> Int { p.x * 10 + p.y }\n"
            "fn opt_i_tag(o: Option<Int>) -> Int { match o { Option::Some(v) => { v + 100 }, Option::None => { -1 } } }\n"
            "fn opt_p_tag(o: Option<Point>) -> Int { match o { Option::Some(v) => { pt_val(v) + 1000 }, Option::None => { -2 } } }\n"
            "fn choose_or_oi(a: Option<Int>, b: Option<Int>, first: Bool) -> Option<Int> {\n"
            "    if first { a } else { b }\n"
            "}\n"
            "fn first_opt_oi(ot: Option<Option<Int>>, dt: Option<Int>) -> Option<Int> {\n"
            "    match ot { Option::Some(v) => { v }, Option::None => { dt } }\n"
            "}\n"
            "fn choose_or_op(a: Option<Point>, b: Option<Point>, first: Bool) -> Option<Point> {\n"
            "    if first { a } else { b }\n"
            "}\n"
            "fn first_opt_op(ot: Option<Option<Point>>, dt: Option<Point>) -> Option<Point> {\n"
            "    match ot { Option::Some(v) => { v }, Option::None => { dt } }\n"
            "}\n"
            "fn main() {\n"
            "    let n0: Option<Int> = Option::None;\n"
            "    let n7: Option<Int> = Option::Some(7);\n"
            "    print(opt_i_tag(choose_or_oi(n0, n7, true)));\n"
            "    print(opt_i_tag(choose_or_oi(n0, n7, false)));\n"
            "    print(opt_i_tag(first_opt_oi(Option::Some(n7), n0)));\n"
            "    print(opt_i_tag(first_opt_oi(Option::None, n7)));\n"
            "    let nn0: Option<Int> = Option::None;\n"
            "    print(opt_i_tag(first_opt_oi(Option::Some(nn0), n7)));\n"
            "    let p0: Option<Point> = Option::None;\n"
            "    let p1: Option<Point> = Option::Some(Point(x: 3, y: 4));\n"
            "    print(opt_p_tag(choose_or_op(p0, p1, true)));\n"
            "    print(opt_p_tag(choose_or_op(p0, p1, false)));\n"
            "    let p8: Option<Point> = Option::Some(Point(x: 8, y: 9));\n"
            "    print(opt_p_tag(first_opt_op(Option::Some(p1), p8)));\n"
            "    print(opt_p_tag(first_opt_op(Option::None, p8)));\n"
            "}\n"
        ),
        concat!(
            "-1\n"
            "107\n"
            "107\n"
            "107\n"
            "-1\n"
            "-2\n"
            "1034\n"
            "1034\n"
            "1089\n"
        ),
    );
}

#[test]
fn inner_block_and_match_binding_shadowing_with_aggregate_t_executes_natively() {
    require_linux!();
    // Inner-block `let item = ...` hides the outer non-parameter local `item`
    // (REQ-005 allows hiding a non-parameter outer local in an inner scope),
    // and the `Option::Some(item)` payload binding hides the outer `Int` local
    // `item` for the arm while its own inner block hides it again. With `T`
    // being Point (24 bytes) or Shape (tagged variant), slot identities and
    // stack offsets must restore the outer `Int` after each scope exit.
    assert_generic_matches_manual(
        "shdw_agg",
        &concat!(
            "record Point { x: Int, y: Int, z: Int }\n"
            "variant Shape { Dot, Size(Int) }\n"
            "fn shadow_t<T: Copy>(v: T, seed: Int, stop: Bool) -> Int {\n"
            "    let mut acc = seed;\n"
            "    let mut i = 0;\n"
            "    while i < 3 {\n"
            "        i = i + 1;\n"
            "        let item = acc;\n"
            "        {\n"
            "            let item = 100 + i;\n"
            "            acc = acc + item;\n"
            "        }\n"
            "        let arm_val = match Option::Some(v) {\n"
            "            Option::Some(item) => {\n"
            "                { let item = 1000 + i; print(item); }\n"
            "                10 + i\n"
            "            },\n"
            "            Option::None => { 0 },\n"
            "        };\n"
            "        acc = acc + arm_val + item;\n"
            "        if i == 2 && stop { return acc; }\n"
            "    }\n"
            "    acc\n"
            "}\n"
            "fn pair_shadow_t<T: Copy>(v: T, a: Int, b: Int) -> Int {\n"
            "    let item = a;\n"
            "    let from_call = match Option::Some(v) {\n"
            "        Option::Some(item) => {\n"
            "            { let item = b + 1; print(item); }\n"
            "            b * 10\n"
            "        },\n"
            "        Option::None => {\n"
            "            print(-9);\n"
            "            0\n"
            "        },\n"
            "    };\n"
            "    from_call + item\n"
            "}\n"
            "fn main() {\n"
            "    let p = Point(x: 1, y: 2, z: 3);\n"
            "    print(shadow_t(p, 5, false));\n"
            "    print(shadow_t(p, 5, true));\n"
            "    print(shadow_t(Shape::Size(7), 10, false));\n"
            "    print(pair_shadow_t(p, 11, 22));\n"
            "    print(pair_shadow_t(Shape::Size(7), 11, 22));\n"
            "    print(pair_shadow_t(42, 3, 4));\n"
            "}\n"
        ),
        &concat!(
            "record Point { x: Int, y: Int, z: Int }\n"
            "variant Shape { Dot, Size(Int) }\n"
            "fn shadow_p(v: Point, seed: Int, stop: Bool) -> Int {\n"
            "    let mut acc = seed;\n"
            "    let mut i = 0;\n"
            "    while i < 3 {\n"
            "        i = i + 1;\n"
            "        let item = acc;\n"
            "        {\n"
            "            let item = 100 + i;\n"
            "            acc = acc + item;\n"
            "        }\n"
            "        let arm_val = match Option::Some(v) {\n"
            "            Option::Some(item) => {\n"
            "                { let item = 1000 + i; print(item); }\n"
            "                10 + i\n"
            "            },\n"
            "            Option::None => { 0 },\n"
            "        };\n"
            "        acc = acc + arm_val + item;\n"
            "        if i == 2 && stop { return acc; }\n"
            "    }\n"
            "    acc\n"
            "}\n"
            "fn shadow_s(v: Shape, seed: Int, stop: Bool) -> Int {\n"
            "    let mut acc = seed;\n"
            "    let mut i = 0;\n"
            "    while i < 3 {\n"
            "        i = i + 1;\n"
            "        let item = acc;\n"
            "        {\n"
            "            let item = 100 + i;\n"
            "            acc = acc + item;\n"
            "        }\n"
            "        let arm_val = match Option::Some(v) {\n"
            "            Option::Some(item) => {\n"
            "                { let item = 1000 + i; print(item); }\n"
            "                10 + i\n"
            "            },\n"
            "            Option::None => { 0 },\n"
            "        };\n"
            "        acc = acc + arm_val + item;\n"
            "        if i == 2 && stop { return acc; }\n"
            "    }\n"
            "    acc\n"
            "}\n"
            "fn pair_shadow_p(v: Point, a: Int, b: Int) -> Int {\n"
            "    let item = a;\n"
            "    let from_call = match Option::Some(v) {\n"
            "        Option::Some(item) => {\n"
            "            { let item = b + 1; print(item); }\n"
            "            b * 10\n"
            "        },\n"
            "        Option::None => {\n"
            "            print(-9);\n"
            "            0\n"
            "        },\n"
            "    };\n"
            "    from_call + item\n"
            "}\n"
            "fn pair_shadow_s(v: Shape, a: Int, b: Int) -> Int {\n"
            "    let item = a;\n"
            "    let from_call = match Option::Some(v) {\n"
            "        Option::Some(item) => {\n"
            "            { let item = b + 1; print(item); }\n"
            "            b * 10\n"
            "        },\n"
            "        Option::None => {\n"
            "            print(-9);\n"
            "            0\n"
            "        },\n"
            "    };\n"
            "    from_call + item\n"
            "}\n"
            "fn pair_shadow_i(v: Int, a: Int, b: Int) -> Int {\n"
            "    let item = a;\n"
            "    let from_call = match Option::Some(v) {\n"
            "        Option::Some(item) => {\n"
            "            { let item = b + 1; print(item); }\n"
            "            b * 10\n"
            "        },\n"
            "        Option::None => {\n"
            "            print(-9);\n"
            "            0\n"
            "        },\n"
            "    };\n"
            "    from_call + item\n"
            "}\n"
            "fn main() {\n"
            "    let p = Point(x: 1, y: 2, z: 3);\n"
            "    print(shadow_p(p, 5, false));\n"
            "    print(shadow_p(p, 5, true));\n"
            "    print(shadow_s(Shape::Size(7), 10, false));\n"
            "    print(pair_shadow_p(p, 11, 22));\n"
            "    print(pair_shadow_s(Shape::Size(7), 11, 22));\n"
            "    print(pair_shadow_i(42, 3, 4));\n"
            "}\n"
        ),
        concat!(
            "1001\n"
            "1002\n"
            "1003\n"
            "832\n"
            "1001\n"
            "1002\n"
            "358\n"
            "1001\n"
            "1002\n"
            "1003\n"
            "872\n"
            "23\n"
            "231\n"
            "23\n"
            "231\n"
            "5\n"
            "43\n"
        ),
    );
}

#[test]
fn result_forwarding_through_branch_and_block_tails_executes_natively() {
    require_linux!();
    // `Result` values are transient: consumed only in place via `match` in
    // `main`, forwarded through `return`/branch/block tails of matching
    // `Result` type, and unwrapped via `?` on a value `if` expression.
    assert_generic_matches_manual(
        "res_fwd_t",
        &concat!(
            "variant ParseError { InvalidDigit, Overflow(Int) }\n"
            "fn step(ok: Bool, tag: Int) -> Result<Int, ParseError> {\n"
            "    print(100 + tag);\n"
            "    if ok { Result::Ok(tag * 3) } else { Result::Err(ParseError::Overflow(tag * 10)) }\n"
            "}\n"
            "fn fwd_g<T: Copy>(x: T, ok1: Bool, ok2: Bool, mode: Int) -> Result<Int, ParseError> {\n"
            "    discard x;\n"
            "    if mode == 0 {\n"
            "        return if ok1 { step(ok1, 1) } else { step(false, 9) };\n"
            "    }\n"
            "    if mode == 1 {\n"
            "        if ok1 { step(ok2, 2) } else { { Result::Ok(77) } }\n"
            "    } else {\n"
            "        match ok1 {\n"
            "            true => { let v = (if ok2 { step(true, 3) } else { Result::Ok(8) })? + 1000; Result::Ok(v) },\n"
            "            false => { Result::Err(ParseError::InvalidDigit) },\n"
            "        }\n"
            "    }\n"
            "}\n"
            "fn main() {\n"
            "    match fwd_g(1, true, true, 0) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(true, false, true, 0) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(2, true, false, 1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(2, false, true, 1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(true, true, true, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(false, true, false, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_g(3, false, true, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "}\n"
        ),
        &concat!(
            "variant ParseError { InvalidDigit, Overflow(Int) }\n"
            "fn step(ok: Bool, tag: Int) -> Result<Int, ParseError> {\n"
            "    print(100 + tag);\n"
            "    if ok { Result::Ok(tag * 3) } else { Result::Err(ParseError::Overflow(tag * 10)) }\n"
            "}\n"
            "fn fwd_i(x: Int, ok1: Bool, ok2: Bool, mode: Int) -> Result<Int, ParseError> {\n"
            "    discard x;\n"
            "    if mode == 0 {\n"
            "        return if ok1 { step(ok1, 1) } else { step(false, 9) };\n"
            "    }\n"
            "    if mode == 1 {\n"
            "        if ok1 { step(ok2, 2) } else { { Result::Ok(77) } }\n"
            "    } else {\n"
            "        match ok1 {\n"
            "            true => { let v = (if ok2 { step(true, 3) } else { Result::Ok(8) })? + 1000; Result::Ok(v) },\n"
            "            false => { Result::Err(ParseError::InvalidDigit) },\n"
            "        }\n"
            "    }\n"
            "}\n"
            "fn fwd_b(x: Bool, ok1: Bool, ok2: Bool, mode: Int) -> Result<Int, ParseError> {\n"
            "    discard x;\n"
            "    if mode == 0 {\n"
            "        return if ok1 { step(ok1, 1) } else { step(false, 9) };\n"
            "    }\n"
            "    if mode == 1 {\n"
            "        if ok1 { step(ok2, 2) } else { { Result::Ok(77) } }\n"
            "    } else {\n"
            "        match ok1 {\n"
            "            true => { let v = (if ok2 { step(true, 3) } else { Result::Ok(8) })? + 1000; Result::Ok(v) },\n"
            "            false => { Result::Err(ParseError::InvalidDigit) },\n"
            "        }\n"
            "    }\n"
            "}\n"
            "fn main() {\n"
            "    match fwd_i(1, true, true, 0) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_b(true, false, true, 0) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_i(2, true, false, 1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_i(2, false, true, 1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_b(true, true, true, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_b(false, true, false, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "    match fwd_i(3, false, true, 2) { Result::Ok(v) => { print(v); }, Result::Err(e) => { match e { ParseError::InvalidDigit => { print(-1); }, ParseError::Overflow(c) => { print(c); } } } }\n"
            "}\n"
        ),
        concat!(
            "101\n"
            "3\n"
            "109\n"
            "90\n"
            "102\n"
            "20\n"
            "77\n"
            "103\n"
            "1009\n"
            "1008\n"
            "-1\n"
        ),
    );
}

#[test]
fn diverging_short_circuit_operands_in_nested_generic_loops_execute_natively() {
    require_linux!();
    assert_generic_matches_manual(
        "div_sc_t",
        &concat!(
            "fn tap(n: Int, b: Bool) -> Bool { print(n); b }\n"
            "fn probe_t<T: Copy>(start: T, alt: T, n: Int, stop: Bool) -> T {\n"
            "    let mut cur = start;\n"
            "    let mut i = 0;\n"
            "    while i < n {\n"
            "        i = i + 1;\n"
            "        let cond = tap(i, i % 2 == 1) && (if i == 2 { tap(200 + i, true) } else { tap(300 + i, false) });\n"
            "        let take_alt = if stop && i == 2 { true } else { cond || tap(400 + i, false) };\n"
            "        if take_alt {\n"
            "            cur = alt;\n"
            "        } else {\n"
            "            let next = if i == 3 { { cur = start; true } } else { false };\n"
            "            if next { continue; }\n"
            "        }\n"
            "        if i >= 4 && !stop { break; }\n"
            "    }\n"
            "    cur\n"
            "}\n"
            "fn main() {\n"
            "    print(probe_t(10, 99, 6, false));\n"
            "    print(probe_t(10, 99, 6, true));\n"
            "    print(probe_t(1, 0, 4, false));\n"
            "    print(probe_t(false, true, 4, true));\n"
            "}\n"
        ),
        &concat!(
            "fn tap(n: Int, b: Bool) -> Bool { print(n); b }\n"
            "fn probe_i(start: Int, alt: Int, n: Int, stop: Bool) -> Int {\n"
            "    let mut cur = start;\n"
            "    let mut i = 0;\n"
            "    while i < n {\n"
            "        i = i + 1;\n"
            "        let cond = tap(i, i % 2 == 1) && (if i == 2 { tap(200 + i, true) } else { tap(300 + i, false) });\n"
            "        let take_alt = if stop && i == 2 { true } else { cond || tap(400 + i, false) };\n"
            "        if take_alt {\n"
            "            cur = alt;\n"
            "        } else {\n"
            "            let next = if i == 3 { { cur = start; true } } else { false };\n"
            "            if next { continue; }\n"
            "        }\n"
            "        if i >= 4 && !stop { break; }\n"
            "    }\n"
            "    cur\n"
            "}\n"
            "fn probe_b(start: Bool, alt: Bool, n: Int, stop: Bool) -> Bool {\n"
            "    let mut cur = start;\n"
            "    let mut i = 0;\n"
            "    while i < n {\n"
            "        i = i + 1;\n"
            "        let cond = tap(i, i % 2 == 1) && (if i == 2 { tap(200 + i, true) } else { tap(300 + i, false) });\n"
            "        let take_alt = if stop && i == 2 { true } else { cond || tap(400 + i, false) };\n"
            "        if take_alt {\n"
            "            cur = alt;\n"
            "        } else {\n"
            "            let next = if i == 3 { { cur = start; true } } else { false };\n"
            "            if next { continue; }\n"
            "        }\n"
            "        if i >= 4 && !stop { break; }\n"
            "    }\n"
            "    cur\n"
            "}\n"
            "fn main() {\n"
            "    print(probe_i(10, 99, 6, false));\n"
            "    print(probe_i(10, 99, 6, true));\n"
            "    print(probe_i(1, 0, 4, false));\n"
            "    print(probe_b(false, true, 4, true));\n"
            "}\n"
        ),
        concat!(
            "1\n"
            "301\n"
            "401\n"
            "2\n"
            "402\n"
            "3\n"
            "303\n"
            "403\n"
            "4\n"
            "404\n"
            "10\n"
            "1\n"
            "301\n"
            "401\n"
            "2\n"
            "3\n"
            "303\n"
            "403\n"
            "4\n"
            "404\n"
            "5\n"
            "305\n"
            "405\n"
            "6\n"
            "406\n"
            "10\n"
            "1\n"
            "301\n"
            "401\n"
            "2\n"
            "402\n"
            "3\n"
            "303\n"
            "403\n"
            "4\n"
            "404\n"
            "1\n"
            "1\n"
            "301\n"
            "401\n"
            "2\n"
            "3\n"
            "303\n"
            "403\n"
            "4\n"
            "404\n"
            "false\n"
        ),
    );
}
