//! Regression tests for template call argument `Copy`-bound parity between
//! plain callers (`main` / non-generic functions) and generic template bodies.
//!
//! RFC 0006 (step 10) specifies that a `Result` or unit argument inferred for
//! `T` fails with `E1137`. Inside a generic template body, argument position
//! prechecks used to intercept unit/`Result` arguments to symbolic `U`
//! parameters with value-context codes (`E1105`/`E1130`) before
//! `infer_template_call` ran, producing different codes from plain callers.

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
    "variant ParseError { InvalidDigit }\n",
    "fn u() {}\n",
    "fn parse_res(b: Bool) -> Result<Int, ParseError> {\n",
    "    if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) }\n",
    "}\n",
    "fn id_t<U: Copy>(x: U) -> U { x }\n",
    "fn gu<U: Copy>(x: U) { let k = x; }\n",
);

#[test]
fn unit_argument_to_template_t_param_reports_e1137_in_plain_and_template_callers() {
    let plain = format!("{PRE}fn main() {{ let q = id_t(u()); gu(u()); }}\n");
    assert_eq!(err_m2(&plain).code, codes::E1137, "plain caller control");

    for expr in ["id_t(u())", "id_t((u()))", "gu(u())", "{ id_t(u()) }"] {
        let src =
            format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ let q = {expr}; t }}\nfn main() {{}}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "template body `{expr}`: {d:?}");
        if !expr.starts_with('{') {
            let stmt_src =
                format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ {expr}; t }}\nfn main() {{}}\n");
            let ds = err_m2(&stmt_src);
            assert_eq!(
                ds.code,
                codes::E1137,
                "statement template body `{expr}`: {ds:?}"
            );
        }
    }
}

#[test]
fn result_argument_to_template_t_param_reports_e1137_in_plain_and_template_callers() {
    for expr in ["id_t(parse_res(b))", "id_t((parse_res(b)))"] {
        let plain = format!("{PRE}fn main() {{ let b = true; let q = {expr}; }}\n");
        assert_eq!(err_m2(&plain).code, codes::E1137, "plain caller `{expr}`");
        for wrap in [
            format!("fn outer<T: Copy>(t: T, b: Bool) -> T {{ let q = {expr}; t }}"),
            format!("fn outer<T: Copy>(t: T, b: Bool) -> T {{ {expr}; t }}"),
        ] {
            let src = format!("{PRE}{wrap}\nfn main() {{}}\n");
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1137, "template body `{wrap}`: {d:?}");
        }
    }
}

#[test]
fn inner_errors_in_template_arguments_still_win_over_inference_and_copy_rules() {
    let missing_var =
        format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ id_t(missing_var) }}\nfn main() {{}}\n");
    assert_eq!(err_m2(&missing_var).code, codes::E1001);
    let missing_fn =
        format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ id_t(missing_fn(1)) }}\nfn main() {{}}\n");
    assert_eq!(err_m2(&missing_fn).code, codes::E1002);
    let field_err =
        format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ id_t(u().x) }}\nfn main() {{}}\n");
    assert_eq!(err_m2(&field_err).code, codes::E1119);
}

#[test]
fn non_copy_concrete_substitution_is_checked_in_check_template_call_bound() {
    for expr in ["id_t(u())", "gu(u())"] {
        let src =
            format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ return {expr}; }}\nfn main() {{}}\n");
        assert_eq!(err_m2(&src).code, codes::E1137, "{expr}");
    }
}

#[test]
fn legal_nested_template_calls_in_symbolic_positions_still_pass() {
    let src = concat!(
        "fn id_t<U: Copy>(x: U) -> U { x }\n",
        "fn wrap<U: Copy>(x: U) -> Option<U> { Option::Some(x) }\n",
        "fn outer<T: Copy>(t: T, b: Bool) -> Option<T> {\n",
        "    let a = id_t(t);\n",
        "    let o: Option<T> = wrap(t);\n",
        "    if b { Option::None } else { o }\n",
        "}\nfn main() { discard outer(1, true); discard outer(true, false); }\n"
    );
    check_m2(src).expect("legal nested template calls must pass");
}
