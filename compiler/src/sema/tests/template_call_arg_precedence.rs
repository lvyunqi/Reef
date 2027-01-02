//! Regression tests for template-call argument error precedence when a
//! sibling argument fixes the callee's type parameter to a concrete type.
//!
//! `Checker::check_call` checks a monomorphized call's arguments in source
//! order and stops at the first failing argument. Definition-site precheck
//! checks arguments before the callee's type parameter is inferred, so an
//! earlier argument can produce a deferrable error (`E1021`, `E1105`,
//! `E1111`, `E1130`, `E1131`, `E1135`) while a later argument fails with a
//! non-deferrable error. Once inference fixes the callee type parameter to a
//! concrete `Copy` type, the earlier argument must be rechecked against its
//! substituted parameter type first, matching the plain checker's source
//! order instead of letting the later argument's error preempt it.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected")
}

const PRELUDE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "variant NetErr { Timeout, Refused(Int) }\n",
    "variant Wrap { W(Int), B(Bool), U }\n",
    "fn u() {}\n",
    "fn one() -> Int { 1 }\n",
    "fn flag() -> Bool { true }\n",
    "fn opt_int() -> Option<Int> { Option::Some(3) }\n",
    "fn opt_bool() -> Option<Bool> { Option::Some(true) }\n",
    "fn parse_res(b: Bool) -> Result<Int, NetErr> { if b { Result::Ok(5) } else { Result::Err(NetErr::Timeout) } }\n",
    "fn id_n(x: Int) -> Int { x }\n",
    "fn take_int(x: Int) -> Int { x }\n",
    "fn take_bool(x: Bool) -> Bool { x }\n",
    "fn take_pair(a: Int, b: Bool) -> Int { a }\n",
    "fn gi<U: Copy>(x: U) -> Int { let k = x; 1 }\n",
    "fn gb<U: Copy>(x: U) -> Bool { let k = x; true }\n",
    "fn gu<U: Copy>(x: U) { let k = x; }\n",
    "fn gp<U: Copy>(x: U) -> Point { let k = x; Point(x: 1, y: 2) }\n",
    "fn gkeep<U: Copy>(x: U) -> U { x }\n",
    "fn gpick<U: Copy>(c: Bool, a: U, b: U) -> U { if c { return a; } b }\n",
    "fn gopt<U: Copy>(o: Option<U>, d: U) -> Option<U> { match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::Some(d) } } }\n",
    "fn gpair_u<U: Copy>(a: U, b: Option<U>) -> U { let t = b; a }\n",
    "fn gun_u<Elem: Copy>(o: Option<Elem>) -> Option<Elem> { o }\n",
    "fn gkeep2<U: Copy>(x: U) -> U { x }\n",
);

#[test]
fn earlier_concrete_argument_error_matches_plain_checker() {
    // (template signature without body, plain parameters, template return
    // suffix, body). Every pair was verified to report the same diagnostic
    // in the ordinary checker once the body is placed in an ordinary
    // function.
    let cases: &[(&str, &str, &str, &str, &str)] = &[
        (
            codes::E1111,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Bool {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Bool",
            "    { gopt(Option::Some(print(n)), -(b)) }",
        ),
        (
            codes::E1111,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Bool {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Bool",
            "    let lb: Bool = gopt(Option::Some(print(1)), -(p));",
        ),
        (
            codes::E1111,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "",
            "    while gopt(Option::Some(print(1)), (7) != (Result::Err(tv))) {n}",
        ),
        (
            codes::E1111,
            "fn probe<Item: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Item, to: Option<Item>) -> Bool {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Bool",
            "    take_bool(gu(gpick(b, print(true), -(b))))",
        ),
        (
            codes::E1021,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    return gb(gpick(b, !(Option::None), (print(1))?));",
        ),
        (
            codes::E1021,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    (gpick(b, { return Option::None; }, (take_bool(1)))) + take_int(1)",
        ),
        (
            codes::E1021,
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    match to { Option::Some(x) => { print(gpick(b, { return Option::None; }, match o { Option::Some(x) => {b}, Option::None => { 0 } })) }, Option::None => { n } }",
        ),
        (
            codes::E1130,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    take_int(gpick(b, (parse_res(b)).x, (Result::Ok(1)) + (n)))",
        ),
        (
            codes::E1130,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    return { gpick(b, (parse_res(b)).x, take_bool(n)) };",
        ),
    ];
    for (expected_code, sig, plain_params, ret_ty, body) in cases {
        let ret_t = if ret_ty.is_empty() {
            String::new()
        } else {
            format!(" {ret_ty}")
        };
        let plain_src =
            format!("{PRELUDE}fn probe({plain_params}){ret_t} {{\n{body}\n}}\nfn main() {{}}\n");
        let tmpl_src = format!("{PRELUDE}{sig}\n{body}\n}}\nfn main() {{}}\n");
        let dp = err_m2(&plain_src);
        let dt = err_m2(&tmpl_src);
        assert_eq!(
            dp.code, *expected_code,
            "plain control for `{body}`: {dp:?}"
        );
        assert_eq!(
            dt.code, dp.code,
            "template code parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.message, dp.message,
            "template message parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.line, dp.location.line,
            "template line parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "template column parity for `{body}`: {dt:?} vs {dp:?}"
        );
    }
}

#[test]
fn non_plain_safe_earlier_argument_recheck_matches_plain_checker() {
    let cases: &[(&str, &str, &str, &str, &str)] = &[
        (
            codes::E1105,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    return gpick(b, ({u()}) && (tv), gpair_u(match to { Option::Some(x) => { c }, Option::None => {b} }, o));",
        ),
        (
            codes::E1111,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Bool {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Bool",
            "    (gpick(b, match to { Option::Some(x) => { print(1) }, Option::None => {tv} }, -(c))) == (true)",
        ),
        (
            codes::E1021,
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Option<Int> {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Option<Int>",
            "    if b { o } else { gpick(b, Point(x: !(Option::None), y: (tv) == (tv)), Option::Some(gopt(to, Option::Some(tv)))) }",
        ),
        (
            codes::E1135,
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "",
            "    return gopt(Option::Some(gpick(b, m, Result::Err(tv))), if b { return n; } else { n });",
        ),
        (
            codes::E1135,
            "fn probe<Item: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Item, to: Option<Item>) -> Point {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Point",
            "    if b { gopt(Option::None, gpick(b, (tv) + (Result::Err(tv)), print(o))) } else {tv}",
        ),
    ];
    for (expected_code, sig, plain_params, ret_ty, body) in cases {
        let ret_t = if ret_ty.is_empty() {
            String::new()
        } else {
            format!(" {ret_ty}")
        };
        let plain_src =
            format!("{PRELUDE}fn probe({plain_params}){ret_t} {{\n{body}\n}}\nfn main() {{}}\n");
        let tmpl_src = format!("{PRELUDE}{sig}\n{body}\n}}\nfn main() {{}}\n");
        let dp = err_m2(&plain_src);
        let dt = err_m2(&tmpl_src);
        assert_eq!(
            dp.code, *expected_code,
            "plain control for `{body}`: {dp:?}"
        );
        assert_eq!(
            dt.code, dp.code,
            "template code parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.message, dp.message,
            "template message parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.line, dp.location.line,
            "template line parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "template column parity for `{body}`: {dt:?} vs {dp:?}"
        );
    }
}

#[test]
fn deferred_symbolic_argument_errors_yield_to_inference_conflicts() {
    let cases: &[(&str, &str, &str, &str, &str)] = &[
        (
            codes::E1139,
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "",
            "    print(gpick(b, gpick(b, print(1), Option::Some(o)), (flag()) != (parse_res(b))));",
        ),
        (
            codes::E1139,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Wrap {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Wrap",
            "    if b { gpick(b, Point(x: 1, y: u()), !(parse_res(b))) }\n    Wrap::U",
        ),
        (
            codes::E1139,
            "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Point {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Point",
            "    { gopt(Option::Some((Wrap::U) || (Option::None)), ({ let q100 = Result::Ok(1); Point(x: 1, y: 2) }).x) }",
        ),
        (
            codes::E1139,
            "fn probe<U: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: U, to: Option<U>) -> Int {",
            "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>",
            "-> Int",
            "    (gopt(Option::Some(take_int(u())), { let q100 = (Result::Err(tv)).x; {b} })) + take_int(1)",
        ),
    ];
    for (expected_code, sig, plain_params, ret_ty, body) in cases {
        let ret_t = if ret_ty.is_empty() {
            String::new()
        } else {
            format!(" {ret_ty}")
        };
        let plain_src =
            format!("{PRELUDE}fn probe({plain_params}){ret_t} {{\n{body}\n}}\nfn main() {{}}\n");
        let tmpl_src = format!("{PRELUDE}{sig}\n{body}\n}}\nfn main() {{}}\n");
        let dp = err_m2(&plain_src);
        let dt = err_m2(&tmpl_src);
        assert_eq!(
            dp.code, *expected_code,
            "plain control for `{body}`: {dp:?}"
        );
        assert_eq!(
            dt.code, dp.code,
            "template code parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.message, dp.message,
            "template message parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.line, dp.location.line,
            "template line parity for `{body}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "template column parity for `{body}`: {dt:?} vs {dp:?}"
        );
    }
}

#[test]
fn earlier_deferred_error_beats_later_non_deferrable_arg_under_symbolic_inference() {
    let sig = "fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Point {";
    let plain_params = "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>";
    let body =
        "    let k1 = gpick(b, gopt(gun_u(to), gpick(b, tv, Result::Ok(1))), { return n; });";
    let plain_src =
        format!("{PRELUDE}fn probe({plain_params}) -> Point {{\n{body}\n}}\nfn main() {{}}\n");
    let tmpl_src = format!("{PRELUDE}{sig}\n{body}\n}}\nfn main() {{}}\n");
    let dp = err_m2(&plain_src);
    let dt = err_m2(&tmpl_src);
    assert_eq!(dp.code, codes::E1135, "plain control: {dp:?}");
    assert_eq!(dt.code, dp.code, "template code: {dt:?} vs {dp:?}");
    assert_eq!(dt.message, dp.message, "template message");
    assert_eq!(dt.location.line, dp.location.line, "template line");
    assert_eq!(dt.location.column, dp.location.column, "template column");
}

#[test]
fn valid_inferred_calls_still_pass_precheck() {
    for body in [
        "    let x = gopt(Option::Some(n), 1);\n    n",
        "    take_int(gpick(b, n, k))",
    ] {
        let plain_src = format!(
            "{PRELUDE}fn probe(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
        );
        let tmpl_src = format!(
            "{PRELUDE}fn probe<T: Copy>(b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
        );
        check_m2(&plain_src).unwrap_or_else(|d| panic!("plain control rejected: {body}: {d:?}"));
        check_m2(&tmpl_src).unwrap_or_else(|d| panic!("template rejected: {body}: {d:?}"));
    }
}
