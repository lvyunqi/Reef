//! Black-box parity tests for `resolve_result_case_header` in
//! `case_match.rs`, shared verbatim by `Checker::check_result_case` and
//! template precheck (`check_result_case_header_bound` in
//! `generic/results.rs`): unknown `Result` case names report `E1019` first
//! (at `case_loc`), then the enclosing context must be a `Result<T, E>`
//! `Context::Return`/`Context::Tail` (`E1135` at the expression location
//! otherwise), and otherwise yield the `Result` variant/case/payload type.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = "variant ParseError { InvalidDigit, Empty }\n";

fn probe_pair(
    plain_fn: &str,
    generic_fn: &str,
    plain_call: &str,
    generic_call: &str,
) -> (Result<(), Diagnostic>, Result<(), Diagnostic>) {
    let plain = format!("{PRE}{plain_fn}\nfn main() {{ {plain_call} }}\n");
    let generic = format!("{PRE}{generic_fn}\nfn main() {{ {generic_call} }}\n");
    (check_m2(&plain), check_m2(&generic))
}

fn assert_both_fail_code(
    label: &str,
    plain_fn: &str,
    generic_fn: &str,
    plain_call: &str,
    generic_call: &str,
    code: &'static str,
) {
    let (p, g) = probe_pair(plain_fn, generic_fn, plain_call, generic_call);
    let dp = p.expect_err(&format!("{label} plain must fail"));
    let dg = g.expect_err(&format!("{label} generic must fail"));
    assert_eq!(dp.code, code, "{label} plain: {dp:?}");
    assert_eq!(dg.code, code, "{label} generic: {dg:?}");
}

#[test]
fn result_header_accepts_return_tail_and_branch_tail_positions() {
    let consume_plain =
        "match f(1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }";
    let consume_gen =
        "match f(true, 1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }";
    let (p1, g1) = probe_pair(
        "fn f(v: Int) -> Result<Int, ParseError> { return Result::Ok(v); }",
        "fn f<T: Copy>(t: T, v: Int) -> Result<Int, ParseError> { discard t; return Result::Ok(v); }",
        consume_plain,
        consume_gen,
    );
    assert!(p1.is_ok(), "{p1:?}");
    assert!(g1.is_ok(), "{g1:?}");

    let (p2, g2) = probe_pair(
        "fn f(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(7) } else { Result::Err(ParseError::Empty) } }",
        "fn f<T: Copy>(t: T, b: Bool) -> Result<Int, ParseError> { discard t; if b { Result::Ok(7) } else { Result::Err(ParseError::Empty) } }",
        "match f(true) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        "match f(true, false) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
    );
    assert!(p2.is_ok(), "{p2:?}");
    assert!(g2.is_ok(), "{g2:?}");
}

#[test]
fn result_header_rejects_non_result_positions_with_e1135() {
    assert_both_fail_code(
        "Int function tail",
        "fn f(p: Int) -> Int { Result::Ok(1) }",
        "fn f<T: Copy>(p: Int, t: T) -> Int { Result::Ok(1) }",
        "",
        "",
        codes::E1135,
    );
    assert_both_fail_code(
        "let initializer (Expected context)",
        "fn f(p: Int) -> Result<Int, ParseError> { let x = Result::Ok(p); Result::Ok(x) }",
        "fn f<T: Copy>(p: Int, t: T) -> Result<Int, ParseError> { discard t; let x = Result::Ok(p); Result::Ok(x) }",
        "match f(1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        "match f(1, true) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        codes::E1135,
    );
    assert_both_fail_code(
        "unit return operand",
        "fn f() { return Result::Err(ParseError::Empty); }",
        "fn f<T: Copy>(t: T) { discard t; return Result::Err(ParseError::Empty); }",
        "f();",
        "f(true);",
        codes::E1135,
    );
}

#[test]
fn unknown_result_case_e1019_beats_e1135_in_both_checkers() {
    assert_both_fail_code(
        "unknown Result case in non-Result fn",
        "fn f() -> Int { Result::Missing(1) }",
        "fn f<T: Copy>(t: T) -> Int { Result::Missing(1) }",
        "",
        "",
        codes::E1019,
    );
    assert_both_fail_code(
        "unknown Result case in Result tail",
        "fn f() -> Result<Int, ParseError> { Result::Bogus(2) }",
        "fn f<T: Copy>(t: T) -> Result<Int, ParseError> { discard t; Result::Bogus(2) }",
        "match f() { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        "match f(true) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        codes::E1019,
    );
}
