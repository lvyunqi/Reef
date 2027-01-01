//! Regression tests for concrete branch-tail joins inside symbolic `T`
//! positions (template arguments, `-> T` returns) in `match`/`if` expressions.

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

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "fn id<U: Copy>(x: U) -> U { x }\n",
    "fn wrap<U: Copy>(x: U) -> Option<U> { Option::Some(x) }\n",
);

#[test]
fn mismatched_concrete_match_arms_report_e1129_in_symbolic_positions() {
    for expr in [
        "match o { Option::Some(v) => { 1 }, Option::None => { true } }",
        "match Option::Some(n) { Option::Some(v) => { true }, Option::None => { 1 } }",
        "match n { 1 => { 1 }, _ => { true } }",
        "{ match o { Option::Some(v) => { 1 }, Option::None => { true } } }",
        "match o { Option::Some(v) => { { 1 } }, Option::None => { true } }",
        "match o { Option::Some(v) => { p }, Option::None => { 1 } }",
    ] {
        let plain_full = format!(
            "record Point {{ x: Int, y: Int }}\nfn id<U: Copy>(x: U) -> U {{ x }}\nfn caller(o: Option<Int>, n: Int, p: Point) {{ let q = id({expr}); }}\nfn main() {{}}\n"
        );
        let dp = err_m2(&plain_full);
        assert_eq!(dp.code, codes::E1129, "plain control expr={expr}: {dp:?}");

        for wrapper in [
            format!("let q = id({expr}); t"),
            format!("let q = wrap({expr}); t"),
            format!("return id({expr});"),
        ] {
            let src = format!(
                "{PRE}fn gen<T: Copy>(t: T, o: Option<T>, n: Int, p: Point) -> T {{ {wrapper} }}\nfn main() {{}}\n"
            );
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1129, "wrapper={wrapper} expr={expr}: {d:?}");
            assert!(!d.message.contains("__mono_") && !d.help.contains("__mono_"));
        }
    }
}

#[test]
fn mismatched_concrete_if_arms_in_symbolic_positions_still_report_e1114() {
    for expr in ["if b { 1 } else { true }", "if b { true } else { 1 }"] {
        for wrapper in [
            format!("let q = id({expr}); t"),
            format!("let q = id(({expr})); t"),
        ] {
            let src = format!(
                "{PRE}fn gen<T: Copy>(t: T, b: Bool) -> T {{ {wrapper} }}\nfn main() {{}}\n"
            );
            assert_eq!(err_m2(&src).code, codes::E1114, "{src}");
        }
    }
}

#[test]
fn agreeing_concrete_match_arms_in_symbolic_positions_pass_and_instantiate() {
    let bodies = [
        "let q = id(match o { Option::Some(v) => { 1 }, Option::None => { 2 } }); t",
        "let q = id(match n { 1 => { true }, _ => { false } }); t",
        "let q = id(match o { Option::Some(v) => { v.x }, Option::None => { p.x } }); t",
        "let q = wrap(match o { Option::Some(v) => { 1 }, Option::None => { { 2 } } }); t",
    ];
    for body in bodies {
        let src = format!(
            "{PRE}fn gen<T: Copy>(t: T, o: Option<Point>, n: Int, p: Point) -> T {{ {body} }}\nfn main() {{\n    discard gen(1, Option::None, 1, Point(x: 1, y: 2));\n    discard gen(true, Option::None, 1, Point(x: 1, y: 2));\n    discard gen(1, Option::Some(Point(x: 3, y: 4)), 2, Point(x: 1, y: 2));\n}}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("valid match join must pass ({body}): {d:?}"));
    }
}
