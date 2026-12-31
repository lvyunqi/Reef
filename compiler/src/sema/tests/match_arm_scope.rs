//! Differential tests for `match` arm scope structure between the ordinary
//! `Checker` (`match_arm_body`: one `push_scope` holding both the pattern
//! binding and the arm's top-level `let` bindings) and template precheck.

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

const PRELUDE: &str = "variant Color { Red, Green(Int), Blue(Int) }\n";

fn assert_match_parity(label: &str, arms_block: &str) {
    let plain_src = format!(
        "{PRELUDE}\nfn probe(c: Color, opt: Option<Int>, n: Int) -> Int {{\n    {arms_block}\n    n\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(c: Color, opt: Option<Int>, n: Int, t: T) -> T {{\n    {arms_block}\n    t\n}}\nfn main() {{}}\n"
    );
    let _ = label;
    let rp = check_m2(&plain_src);
    let rg = check_m2(&gen_src);
    match (rp, rg) {
        (Err(dp), Err(dg)) => {
            assert_eq!(dg.code, dp.code, "{label}: plain={dp:?} gen={dg:?}");
            assert_eq!(dg.message, dp.message, "{label}");
            assert_eq!(dg.help, dp.help, "{label}");
        }
        (Ok(()), Ok(())) => {}
        (a, b) => panic!("{label}: plain={a:?} gen={b:?}"),
    }
}

#[test]
fn let_shadowing_arm_pattern_binding_in_same_block_is_e1009() {
    assert_match_parity(
        "Some(v) same-block let v",
        "match opt { Option::Some(v) => { let v = 1; print(v); }, Option::None => { print(0); } }",
    );
    assert_match_parity(
        "Some(v) same-block let mut v",
        "match opt { Option::Some(v) => { let mut v = 1; print(v); }, Option::None => { print(0); } }",
    );
    assert_match_parity(
        "Color::Green(v) same-block let v",
        "match c { Color::Red => { print(0); }, Color::Green(v) => { let v = 2; print(v); }, Color::Blue(v) => { print(v); } }",
    );

    let plain_src = format!(
        "{PRELUDE}\nfn probe(opt: Option<Int>, n: Int) -> Int {{\n    match opt {{ Option::Some(v) => {{ let v = 1; v }}, Option::None => {{ 0 }} }}\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(opt: Option<Int>, t: T) -> T {{\n    match opt {{ Option::Some(v) => {{ let v = t; v }}, Option::None => {{ t }} }}\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&plain_src).expect_err("plain same-block let v must fail");
    let dg = check_m2(&gen_src).expect_err("template same-block let v must fail");
    assert_eq!(dp.code, codes::E1009, "{dp:?}");
    assert_eq!(dg.code, codes::E1009, "{dg:?}");
}

#[test]
fn nested_block_shadowing_pattern_binding_remains_legal() {
    assert_match_parity(
        "nested block shadow v",
        "match opt { Option::Some(v) => { { let v = 5; print(v); } print(v); }, Option::None => { print(0); } }",
    );
    assert_match_parity(
        "pattern binding named n like outer param",
        "match opt { Option::Some(n) => { print(n); }, Option::None => { print(0); } }",
    );
}

#[test]
fn assign_to_immutable_pattern_binding_reports_e1106() {
    assert_match_parity(
        "assign to Some(v) binding",
        "match opt { Option::Some(v) => { v = 2; }, Option::None => { print(0); } }",
    );
}

#[test]
fn arm_pattern_let_shadowing_outer_param_after_pattern_binding() {
    assert_match_parity(
        "let n in Some(n) arm",
        "match opt { Option::Some(n) => { let n = 1; print(n); }, Option::None => { print(0); } }",
    );
}

#[test]
fn match_scrutinee_errors_precede_pattern_and_arm_errors() {
    let plain_src = format!(
        "{PRELUDE}\nfn probe(n: Int) -> Int {{\n    match missing_scrut {{ _ => {{ missing_arm }} }}\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{\n    match missing_scrut {{ _ => {{ missing_arm }} }}\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&plain_src).expect_err("plain must fail");
    let dg = check_m2(&gen_src).expect_err("template must fail");
    assert_eq!(dg.code, dp.code, "plain={dp:?} gen={dg:?}");
}
