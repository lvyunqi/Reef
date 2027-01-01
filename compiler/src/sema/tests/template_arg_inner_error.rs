//! Regression tests for P2-02: inner argument semantic errors in template
//! call arguments must be reported at their own source position before outer
//! template inference failures (`E1138`), never exposing `__mono_` instance names.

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
    check_m2(source).expect_err("expected program to be rejected")
}

const PRELUDE: &str = r#"variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn unit_f() {}
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn id<U: Copy>(v: U) -> U { v }
fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gu<T: Copy>(x: T) { let k = x; }
fn first_or<T: Copy>(value: Option<T>, fallback: T) -> T {
    match value { Option::Some(v) => { v }, Option::None => { fallback } }
}
"#;

fn assert_rejected(src: &str, expected_code: &str, expected_line: u64) {
    let d = err_m2(src);
    assert_eq!(
        d.code, expected_code,
        "expected {expected_code}, got {d:?} for:\n{src}"
    );
    assert_eq!(
        d.location.line, expected_line,
        "expected error on line {expected_line}, got {d:?} for:\n{src}"
    );
    assert!(
        !d.message.contains("__mono_")
            && !d.help.contains("__mono_")
            && !d.reason.contains("__mono_"),
        "internal mangled name leaked into diagnostic: {d:?}"
    );
}

#[test]
fn unknown_inner_callee_and_constructor_report_e1002_before_e1138() {
    // Review report's exact minimal reproduction.
    assert_rejected(
        &format!("{PRELUDE}fn main() {{\n    let a = id(missing_function(1));\n}}\n"),
        codes::E1002,
        16,
    );

    // Multiple enclosing positions in non-generic callers.
    let wrappers = [
        (
            "fn caller(x: Int)",
            "    let v = id(__ARG__);\n    print(1);",
        ),
        ("fn caller(x: Int) -> Int", "    return id(__ARG__);"),
        (
            "fn caller(x: Int)",
            "    take_int(id(__ARG__));\n    print(1);",
        ),
        ("fn caller(x: Int)", "    if id(__ARG__) { print(1); }"),
    ];
    for (sig, body_tpl) in wrappers {
        for (inner, code) in [
            ("missing_function(1)", codes::E1002),
            ("PointMissing(x: 1)", codes::E1002),
            ("u().x", codes::E1119),
            ("gu(1).x", codes::E1119),
            ("parse_res(true)?", codes::E1133),
            ("1?", codes::E1132),
            ("id(missing_function(2))", codes::E1002),
        ] {
            let body = body_tpl.replace("__ARG__", inner);
            let src = format!("{PRELUDE}{sig} {{\n{body}\n}}\nfn main() {{}}\n");
            assert_rejected(&src, code, 16);
        }
    }
}

#[test]
fn inner_question_error_uses_enclosing_function_return_context() {
    // In a non-Result function, ? inside an id(...) argument reports E1133.
    let src_non_res = format!(
        "{PRELUDE}fn caller(b: Bool) -> Int {{\n    return id(parse_res(b)?);\n}}\nfn main() {{}}\n"
    );
    assert_rejected(&src_non_res, codes::E1133, 16);

    // In a Result-returning function with matching error type, ? unwraps the
    // inner `Result` and wrapping the resulting `Int` in `Result::Ok` is legal.
    let src_res = format!(
        "{PRELUDE}fn caller(b: Bool) -> Result<Int, ParseError> {{\n    return Result::Ok(id(parse_res(b)?));\n}}\nfn main() {{}}\n"
    );
    check_m2(&src_res).expect("legal ? inside id argument in Result function must pass");
}

#[test]
fn valid_template_calls_and_e1138_contracts_are_preserved() {
    // Legitimate inference and nested template calls in plain functions.
    let ok = format!(
        "{PRELUDE}fn main() {{\n    print(id(gi(1)));\n    print(id(id(7)));\n    print(first_or(Option::None, 42));\n}}\n"
    );
    check_m2(&ok).expect("valid template calls must still be accepted");

    // Option::None alone still reports E1138 (not E1021) in non-generic callers.
    assert_rejected(
        &format!("{PRELUDE}fn main() {{\n    let a = id(Option::None);\n    discard a;\n}}\n"),
        codes::E1138,
        16,
    );

    // Diverging Never arguments without a T source still report E1138.
    assert_rejected(
        &format!("{PRELUDE}fn main() {{\n    let a = id({{ loop {{}} }});\n    discard a;\n}}\n"),
        codes::E1138,
        16,
    );

    // Plain unit call argument still reports E1137 Copy bound (not E1105/E1138).
    assert_rejected(
        &format!("{PRELUDE}fn main() {{\n    id(unit_f());\n}}\n"),
        codes::E1137,
        16,
    );

    // Generic unit-returning template call argument also reports E1137 after
    // inner monomorphization rewriting (its instance return type is unit).
    assert_rejected(
        &format!("{PRELUDE}fn main() {{\n    id(gu(1));\n}}\n"),
        codes::E1137,
        16,
    );
}

#[test]
fn template_bodies_also_prioritize_inner_argument_errors() {
    for (body, code) in [
        ("id(missing_function(1))", codes::E1002),
        ("id(u().x)", codes::E1119),
        ("id(PointMissing(x: 1))", codes::E1002),
    ] {
        let src = format!("{PRELUDE}fn outer<T: Copy>(x: T) -> Int {{ {body} }}\nfn main() {{}}\n");
        assert_rejected(&src, code, 15);
    }

    // Valid uncalled template still passes definition precheck and instantiates.
    let ok = format!(
        "{PRELUDE}fn outer<T: Copy>(x: T) -> T {{ id(x) }}\nfn main() {{ print(outer(1)); print(outer(true)); }}\n"
    );
    check_m2(&ok).expect("valid template id(x) must pass");
}
