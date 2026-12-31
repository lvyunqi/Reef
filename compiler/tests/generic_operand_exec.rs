//! Native machine-code differential tests for composed generic template
//! constructs sharing the unified precheck position walker: value-block
//! operands and tails, `discard` on symbolic `T`, `Option<Option<T>>` with
//! partial `Option::None` inference, and `Result` forwarding through value
//! blocks and branches alongside postfix `?`.
//!
//! Linux x86-64 only, matching `e2e.rs`.

#[path = "support/mod.rs"]
mod support;

use std::fs;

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

fn assert_matches_manual(tag: &str, generic_src: &str, manual_src: &str, expected_stdout: &str) {
    let g = build_and_run(&format!("{tag}_g"), generic_src);
    let m = build_and_run(&format!("{tag}_m"), manual_src);
    assert_eq!(g.status, 0, "{tag} generic failed: {}", g.err());
    assert_eq!(m.status, 0, "{tag} manual failed: {}", m.err());
    assert_eq!(
        (g.status, g.out(), g.err()),
        (m.status, m.out(), m.err()),
        "{tag}: generic and handwritten specializations diverged"
    );
    assert_eq!(g.out(), expected_stdout, "{tag} unexpected stdout");
    assert_eq!(g.err(), "", "{tag} unexpected stderr");
}

#[test]
fn generic_value_block_operands_and_discard_execute_natively() {
    require_linux!();
    assert_matches_manual(
        "blk_sel",
        r###"record Point { x: Int, y: Int }
variant Tag { Alpha(Int), Beta, Gamma }
fn touch<T: Copy>(v: T) { discard v; }
fn touch_i(v: Int) { discard v; }
fn touch_b(v: Bool) { discard v; }
fn touch_p(v: Point) { discard v; }
fn touch_t(v: Tag) { discard v; }
fn show_i(v: Int) { print(v); }
fn show_b(v: Bool) { print(v); }
fn show_p(v: Point) { print(v.x); print(v.y); }
fn show_t(v: Tag) {
    match v {
        Tag::Alpha(n) => { print(n); },
        Tag::Beta => { print(100); },
        Tag::Gamma => { print(200); },
    }
}
fn tag_of(n: Int) -> Tag {
    if n == 5 { Tag::Beta } else { if n == 6 { Tag::Gamma } else { Tag::Alpha(n) } }
}
fn select_g<T: Copy>(a: T, b: T, mode: Int, flag: Bool) -> T {
    touch(a);
    let base = {
        let c = a;
        { c }
    };
    if (mode > 0) && (1 + 2 < 5) && flag {
        { base }
    } else {
        if mode < 0 { return b; }
        match tag_of(mode) {
            Tag::Alpha(tag_n) => { { b } },
            Tag::Beta => { base },
            Tag::Gamma => { let z = b; z },
        }
    }
}
fn main() {
    show_i(select_g(3, 9, 1, true));
    show_i(select_g(3, 9, 5, false));
    show_i(select_g(3, 9, 6, false));
    show_i(select_g(3, 9, 2, false));
    show_i(select_g(3, 9, -1, true));
    show_b(select_g(true, false, 1, true));
    show_b(select_g(true, false, -1, true));
    show_p(select_g(Point(x: 1, y: 2), Point(x: 4, y: 5), 0, false));
    show_p(select_g(Point(x: 1, y: 2), Point(x: 4, y: 5), 2, true));
    show_t(select_g(Tag::Alpha(7), Tag::Gamma, -3, true));
    show_t(select_g(Tag::Alpha(7), Tag::Gamma, 3, true));
}
"###,
        r###"record Point { x: Int, y: Int }
variant Tag { Alpha(Int), Beta, Gamma }
fn touch_i(v: Int) { discard v; }
fn touch_b(v: Bool) { discard v; }
fn touch_p(v: Point) { discard v; }
fn touch_t(v: Tag) { discard v; }
fn show_i(v: Int) { print(v); }
fn show_b(v: Bool) { print(v); }
fn show_p(v: Point) { print(v.x); print(v.y); }
fn show_t(v: Tag) {
    match v {
        Tag::Alpha(n) => { print(n); },
        Tag::Beta => { print(100); },
        Tag::Gamma => { print(200); },
    }
}
fn tag_of(n: Int) -> Tag {
    if n == 5 { Tag::Beta } else { if n == 6 { Tag::Gamma } else { Tag::Alpha(n) } }
}
fn select_i(a: Int, b: Int, mode: Int, flag: Bool) -> Int {
    touch_i(a);
    let base = {
        let c = a;
        { c }
    };
    if (mode > 0) && (1 + 2 < 5) && flag {
        { base }
    } else {
        if mode < 0 { return b; }
        match tag_of(mode) {
            Tag::Alpha(tag_n) => { { b } },
            Tag::Beta => { base },
            Tag::Gamma => { let z = b; z },
        }
    }
}
fn select_b(a: Bool, b: Bool, mode: Int, flag: Bool) -> Bool {
    touch_b(a);
    let base = {
        let c = a;
        { c }
    };
    if (mode > 0) && (1 + 2 < 5) && flag {
        { base }
    } else {
        if mode < 0 { return b; }
        match tag_of(mode) {
            Tag::Alpha(tag_n) => { { b } },
            Tag::Beta => { base },
            Tag::Gamma => { let z = b; z },
        }
    }
}
fn select_p(a: Point, b: Point, mode: Int, flag: Bool) -> Point {
    touch_p(a);
    let base = {
        let c = a;
        { c }
    };
    if (mode > 0) && (1 + 2 < 5) && flag {
        { base }
    } else {
        if mode < 0 { return b; }
        match tag_of(mode) {
            Tag::Alpha(tag_n) => { { b } },
            Tag::Beta => { base },
            Tag::Gamma => { let z = b; z },
        }
    }
}
fn select_t(a: Tag, b: Tag, mode: Int, flag: Bool) -> Tag {
    touch_t(a);
    let base = {
        let c = a;
        { c }
    };
    if (mode > 0) && (1 + 2 < 5) && flag {
        { base }
    } else {
        if mode < 0 { return b; }
        match tag_of(mode) {
            Tag::Alpha(tag_n) => { { b } },
            Tag::Beta => { base },
            Tag::Gamma => { let z = b; z },
        }
    }
}
fn main() {
    show_i(select_i(3, 9, 1, true));
    show_i(select_i(3, 9, 5, false));
    show_i(select_i(3, 9, 6, false));
    show_i(select_i(3, 9, 2, false));
    show_i(select_i(3, 9, -1, true));
    show_b(select_b(true, false, 1, true));
    show_b(select_b(true, false, -1, true));
    show_p(select_p(Point(x: 1, y: 2), Point(x: 4, y: 5), 0, false));
    show_p(select_p(Point(x: 1, y: 2), Point(x: 4, y: 5), 2, true));
    show_t(select_t(Tag::Alpha(7), Tag::Gamma, -3, true));
    show_t(select_t(Tag::Alpha(7), Tag::Gamma, 3, true));
}
"###,
        r###"3
3
9
9
9
true
false
4
5
1
2
200
7
"###,
    );
}

#[test]
fn generic_result_forwarding_and_question_in_blocks_executes_natively() {
    require_linux!();
    assert_matches_manual(
        "res_fwd",
        r###"variant AppErr { Bad, Range(Int) }
fn fetch(ok: Bool, v: Int) -> Result<Int, AppErr> {
    if ok { Result::Ok(v) } else { Result::Err(AppErr::Bad) }
}
fn flow_g<T: Copy>(fa: Bool, fb: Bool, pick: Bool, early: Bool, s: T) -> Result<Int, AppErr> {
    discard s;
    let a = fetch(fa, 11)?;
    let b = { fetch(fb, a + 2)? };
    if pick {
        if a + b > 20 { Result::Ok(a * 3 + b) } else { Result::Err(AppErr::Range(a + b)) }
    } else {
        { if early { return Result::Err(AppErr::Range(77)); } Result::Ok(b - a) }
    }
}
fn main() {
    match flow_g(true, true, true, false, 0) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_g(true, true, true, false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_g(false, true, true, false, 3) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_g(true, false, false, false, 5) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_g(true, true, false, true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_g(true, true, false, false, 7) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
}
"###,
        r###"variant AppErr { Bad, Range(Int) }
fn fetch(ok: Bool, v: Int) -> Result<Int, AppErr> {
    if ok { Result::Ok(v) } else { Result::Err(AppErr::Bad) }
}
fn flow_i(fa: Bool, fb: Bool, pick: Bool, early: Bool, s: Int) -> Result<Int, AppErr> {
    discard s;
    let a = fetch(fa, 11)?;
    let b = { fetch(fb, a + 2)? };
    if pick {
        if a + b > 20 { Result::Ok(a * 3 + b) } else { Result::Err(AppErr::Range(a + b)) }
    } else {
        { if early { return Result::Err(AppErr::Range(77)); } Result::Ok(b - a) }
    }
}
fn flow_b(fa: Bool, fb: Bool, pick: Bool, early: Bool, s: Bool) -> Result<Int, AppErr> {
    discard s;
    let a = fetch(fa, 11)?;
    let b = { fetch(fb, a + 2)? };
    if pick {
        if a + b > 20 { Result::Ok(a * 3 + b) } else { Result::Err(AppErr::Range(a + b)) }
    } else {
        { if early { return Result::Err(AppErr::Range(77)); } Result::Ok(b - a) }
    }
}
fn main() {
    match flow_i(true, true, true, false, 0) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_b(true, true, true, false, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_i(false, true, true, false, 3) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_i(true, false, false, false, 5) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_b(true, true, false, true, true) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
    match flow_i(true, true, false, false, 7) {
        Result::Ok(v) => { print(v); },
        Result::Err(e) => {
            match e {
                AppErr::Bad => { print(-1); },
                AppErr::Range(n) => { print(n); },
            }
        }
    }
}
"###,
        r###"46
46
-1
-1
77
2
"###,
    );
}

#[test]
fn generic_nested_option_inference_and_inner_templates_execute_natively() {
    require_linux!();
    assert_matches_manual(
        "nest_opt",
        r###"fn unwrap_g<U: Copy>(v: Option<U>, d: U) -> U {
    match v { Option::Some(x) => { { x } }, Option::None => { d } }
}
fn nest_g<U: Copy>(outer: Option<Option<U>>, inner_d: Option<U>, fallback: U, b: Bool) -> U {
    let first = unwrap_g(inner_d, fallback);
    match outer {
        Option::Some(mid) => { unwrap_g(mid, first) },
        Option::None => { if b { first } else { return fallback; } },
    }
}
fn main() {
    print(nest_g(Option::None, Option::Some(7), 42, true));
    print(nest_g(Option::None, Option::None, 42, false));
    print(nest_g(Option::Some(Option::Some(5)), Option::Some(8), 9, true));
    print(nest_g(Option::Some(Option::None), Option::None, 3, true));
    print(nest_g(Option::Some(Option::Some(true)), Option::None, false, true));
    print(nest_g(Option::None, Option::Some(false), true, false));
}
"###,
        r###"fn unwrap_i(v: Option<Int>, d: Int) -> Int {
    match v { Option::Some(x) => { { x } }, Option::None => { d } }
}
fn unwrap_b(v: Option<Bool>, d: Bool) -> Bool {
    match v { Option::Some(x) => { { x } }, Option::None => { d } }
}
fn nest_i(outer: Option<Option<Int>>, inner_d: Option<Int>, fallback: Int, b: Bool) -> Int {
    let first = unwrap_i(inner_d, fallback);
    match outer {
        Option::Some(mid) => { unwrap_i(mid, first) },
        Option::None => { if b { first } else { return fallback; } },
    }
}
fn nest_b(outer: Option<Option<Bool>>, inner_d: Option<Bool>, fallback: Bool, b: Bool) -> Bool {
    let first = unwrap_b(inner_d, fallback);
    match outer {
        Option::Some(mid) => { unwrap_b(mid, first) },
        Option::None => { if b { first } else { return fallback; } },
    }
}
fn main() {
    print(nest_i(Option::None, Option::Some(7), 42, true));
    print(nest_i(Option::None, Option::None, 42, false));
    print(nest_i(Option::Some(Option::Some(5)), Option::Some(8), 9, true));
    print(nest_i(Option::Some(Option::None), Option::None, 3, true));
    print(nest_b(Option::Some(Option::Some(true)), Option::None, false, true));
    print(nest_b(Option::None, Option::Some(false), true, false));
}
"###,
        r###"7
42
5
3
true
true
"###,
    );
}
