//! Differential and regression tests for generic template precheck bridging.

use super::check::check_with_edition;
use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn checked(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    check_with_edition(&program, Edition::M2).map(|_| ())
}

fn err(source: &str) -> Diagnostic {
    checked(source).expect_err("expected M2 program to be rejected")
}

#[test]
fn uncalled_templates_delegate_non_t_positions_to_plain_checker() {
    let prelude = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn take_int(v: Int) -> Int { v }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;
    let pairs = [
        (
            "fn plain() { let x: Int = 1; x = 2; }",
            "fn gen<T: Copy>(t: T) { let x: Int = 1; x = 2; }",
            codes::E1106,
        ),
        (
            "fn plain() { let mut x = 1; x = true; }",
            "fn gen<T: Copy>(t: T) { let mut x = 1; x = true; }",
            codes::E1101,
        ),
        (
            "fn plain() { take_int(true); }",
            "fn gen<T: Copy>(t: T) { take_int(true); }",
            codes::E1101,
        ),
        (
            "fn plain() { Color(1); }",
            "fn gen<T: Copy>(t: T) { Color(1); }",
            codes::E1018,
        ),
        (
            "fn plain() { Point(1); }",
            "fn gen<T: Copy>(t: T) { Point(1); }",
            codes::E1120,
        ),
        (
            "fn plain() -> Option<Int> { Option::None() }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::None() }",
            codes::E1017,
        ),
        (
            "fn plain() -> Option<Int> { Option::None(1) }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::None(1) }",
            codes::E1017,
        ),
        (
            "fn plain() -> Option<Int> { Option::Some }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::Some }",
            codes::E1017,
        ),
        (
            "fn plain() -> Int { Option::Some }",
            "fn gen<T: Copy>(t: T) -> Int { Option::Some }",
            codes::E1021,
        ),
        (
            "fn plain() -> Result<Int, ParseError> { Result::Ok }",
            "fn gen<T: Copy>(t: T) -> Result<Int, ParseError> { Result::Ok }",
            codes::E1017,
        ),
        (
            "fn plain() -> Result<Int, ParseError> { let x = Result::Ok(1); 0 }",
            "fn gen<T: Copy>(t: T) -> Result<Int, ParseError> { let x = Result::Ok(1); 0 }",
            codes::E1135,
        ),
        (
            "fn plain() -> Int { if true { take_int(1) } }",
            "fn gen<T: Copy>(t: T) -> Int { if true { take_int(1) } }",
            codes::E1113,
        ),
        (
            "fn plain(b: Bool) { if b { take_int(1) } }",
            "fn gen<T: Copy>(t: T, b: Bool) { if b { take_int(1) } }",
            codes::E1112,
        ),
        (
            "fn plain() -> Int { parse_res(true)? }",
            "fn gen<T: Copy>(t: T) -> Int { parse_res(true)? }",
            codes::E1133,
        ),
    ];
    for (plain_body, gen_body, want) in pairs {
        let plain_src = format!("{prelude}{plain_body}\nfn main() {{}}\n");
        let gen_src = format!("{prelude}{gen_body}\nfn main() {{}}\n");
        let dp = err(&plain_src);
        let dg = err(&gen_src);
        assert_eq!(dp.code, want, "plain control: {plain_body} -> {dp:?}");
        assert_eq!(
            dg.code, dp.code,
            "uncalled template mismatch for {gen_body}: plain={dp:?} gen={dg:?}"
        );
        assert_eq!(dg.message, dp.message, "message mismatch for {gen_body}");
        assert_eq!(dg.help, dp.help, "help mismatch for {gen_body}");
    }
}

#[test]
fn symbolic_param_context_does_not_confuse_match_scrutinee_or_question_with_t_expectation() {
    // In an Option<T>-returning template, a match scrutinee is a ConsumeResult position,
    // NOT an Option<T> expected position: bare Option::None scrutinee must fail E1021.
    let bad_match = concat!(
        "fn f<T: Copy>(o: Option<T>) -> Option<T> {\n",
        "    match Option::None { Option::Some(v) => { Option::Some(v) }, Option::None => { o } }\n",
        "}\nfn main() {}\n",
    );
    assert_eq!(err(bad_match).code, codes::E1021);

    // Same for ? operand: `Option::None?` is an untyped constructor operand (E1021),
    // not a `-> Option<T>` expectation.
    let bad_q = concat!(
        "variant E { A }\n",
        "fn f<T: Copy>(x: T) -> Option<T> { let y = Option::None?; Option::Some(x) }\n",
        "fn main() {}\n",
    );
    // `?` in non-Result function fails E1133 (non-Result enclosing function) or E1132; assert it is NOT silently accepted.
    assert!(
        checked(bad_q).is_err(),
        "Option::None? must not be accepted"
    );

    // Valid symbolic positions in Option<T>-returning template still pass:
    // Option::None tail, Option::Some(x), and bare x in -> T? x in -> Option<T> fails E1137.
    let good_none = concat!(
        "fn f<T: Copy>(o: Option<T>, b: Bool) -> Option<T> {\n",
        "    if b { o } else { Option::None }\n",
        "}\nfn main() {}\n",
    );
    checked(good_none).expect("Option::None in Option<T> else branch is valid");

    let bad_shape = concat!(
        "fn f<T: Copy>(o: Option<T>) -> Option<T> { Option::None(1) }\n",
        "fn main() {}\n",
    );
    assert_eq!(err(bad_shape).code, codes::E1017);
}
