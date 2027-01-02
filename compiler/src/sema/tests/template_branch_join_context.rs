//! Parity tests for branch joins in symbolic type-parameter positions.
//!
//! Once an earlier completing branch of an `if`/`match` inside a
//! `Context::SymbolicParam` position fixes the join type to a concrete `HType`,
//! later branches are checked against that expected type through the ordinary
//! checker, so an inner block or `Option::Some` payload mismatch reports
//! `E1101` while a concrete branch tail mismatch still reports `E1114`/`E1129`.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn run_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2).expect("source lexes");
    let program = parse_with_edition(&tokens, Edition::M2).expect("source parses");
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "fn u() {}\n",
    "fn flag() -> Bool { true }\n",
    "fn gopt<U: Copy>(o: Option<U>, d: U) -> Option<U> { match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::Some(d) } } }\n",
    "fn gpick<U: Copy>(c: Bool, a: U, b: U) -> U { if c { return a; } b }\n",
    "fn gi<U: Copy>(x: U) -> Int { let k = x; 1 }\n",
    "fn gb<U: Copy>(x: U) -> Bool { let k = x; true }\n",
    "fn gpair_u<U: Copy>(a: U, b: Option<U>) -> U { let t = b; a }\n",
    "fn gkeep<U: Copy>(x: U) -> U { x }\n",
);

#[test]
fn later_branch_inherits_concrete_join_inside_symbolic_position() {
    // (template signature, plain parameters, plain return type, body)
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    gi(if b { Option::Some(b) } else { -(Option::Some(1)) })",
        ),
        (
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    gi(if b {b} else { {n} })",
        ),
        (
            "fn probe<Item: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Item, to: Option<Item>) -> Point {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Point",
            "    { gopt(gkeep(to), if b { Option::Some(o) } else { Option::Some(1) }) }\n    p",
        ),
        (
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    match to { Option::Some(x) => { gopt(gkeep(to), match to { Option::Some(x) => {n}, Option::None => { {b} } }) }, Option::None => { n } }",
        ),
        (
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Bool {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Bool",
            "    (gpick(b, match o { Option::Some(x) => { Option::Some(b) }, Option::None => { -(Option::Some(1)) } }, gpair_u(tv))) == (true)",
        ),
        (
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "",
            "    return gpick(b, !(flag()), match to { Option::Some(x) => {o}, Option::None => { Option::Some(o) } });",
        ),
        (
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Option<Int> {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Option<Int>",
            "    if b { gi(gpick(b, (flag()), match to { Option::Some(x) => {o}, Option::None => { Option::Some(o) } })) } else { o }",
        ),
        (
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    return gb(if b {n} else { if b { o } else { u() } });",
        ),
    ];
    for (sig, params, ret, body) in cases {
        let ret_t = if ret.is_empty() {
            String::new()
        } else {
            format!(" {ret}")
        };
        let plain_src = format!("{PRE}fn probe({params}){ret_t} {{\n{body}\n}}\nfn main() {{}}\n");
        let tmpl_src = format!("{PRE}{sig}\n{body}\n}}\nfn main() {{}}\n");
        let dp = run_m2(&plain_src).expect_err("plain control must reject");
        let dt = run_m2(&tmpl_src).expect_err("template probe must reject");
        assert_eq!(dt.code, dp.code, "body={body}: {dt:?} vs {dp:?}");
        assert_eq!(dt.location, dp.location, "body={body}");
        assert_eq!(dt.message, dp.message, "body={body}");
    }
}

#[test]
fn concrete_sibling_branch_mismatch_still_reports_e1114_and_e1129() {
    let if_src = concat!(
        "fn fail<T: Copy>(b: Bool, t: T) -> T {\n",
        "    let q = id(if b { 1 } else { true });\n",
        "    t\n",
        "}\n",
        "fn id<U: Copy>(x: U) -> U { x }\n",
        "fn main() {}\n",
    );
    assert_eq!(run_m2(if_src).expect_err("mismatch").code, codes::E1114);
    let match_src = concat!(
        "fn fail<T: Copy>(t: T, o: Option<T>) -> T {\n",
        "    let q = id(match o { Option::Some(v) => { 1 }, Option::None => { true } });\n",
        "    t\n",
        "}\n",
        "fn id<U: Copy>(x: U) -> U { x }\n",
        "fn main() {}\n",
    );
    assert_eq!(run_m2(match_src).expect_err("mismatch").code, codes::E1129);
}

#[test]
fn matching_concrete_join_branches_in_symbolic_position_pass() {
    let src = format!(
        "{PRE}fn probe<T: Copy>(b: Bool, tv: T, o: Option<Int>) -> Int {{\n    gi(if b {{ o }} else {{ o }})\n}}\nfn main() {{}}\n"
    );
    run_m2(&src).expect("matching concrete joins in a symbolic position pass");
}
