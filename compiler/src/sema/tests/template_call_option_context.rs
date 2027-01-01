//! Regression tests for template-call argument recheck after the callee's
//! type parameter is inferred to a concrete type from sibling arguments.
//!
//! Verifies that `Option<U>` / `U` parameter positions whose branch context
//! depended on the inferred `U` (such as `if b { Option::None } else { o }`)
//! report the exact same precheck diagnostics in uncalled templates as the
//! corresponding plain functions checked by `Checker`, and that valid
//! inferred-argument calls remain accepted.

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
    "fn gopt<U: Copy>(o: Option<U>, d: U) -> Option<U> {\n",
    "    match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::Some(d) } }\n",
    "}\n",
    "fn gi<U: Copy>(x: U) -> Int { let k = x; 1 }\n",
);

const PARAMS_PLAIN: &str =
    "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: Int, to: Option<Int>";
const PARAMS_GEN: &str =
    "b: Bool, c: Bool, n: Int, m: Int, k: Int, o: Option<Int>, p: Point, tv: T, to: Option<T>";

fn plain_src(body: &str) -> String {
    format!("{PRELUDE}fn probe({PARAMS_PLAIN}) -> Int {{\n{body}\n}}\nfn main() {{}}\n")
}

fn template_src(body: &str) -> String {
    format!("{PRELUDE}fn probe<T: Copy>({PARAMS_GEN}) -> Int {{\n{body}\n}}\nfn main() {{}}\n")
}

#[test]
fn inferred_option_param_context_matches_plain_checker() {
    for (expected_code, body) in [
        (
            codes::E1114,
            "let k1 = gopt(if b { Option::None } else { o }, Option::Some(1));\n    n",
        ),
        (
            codes::E1114,
            "discard gopt(if b { Option::None } else { o }, Point(x: 1, y: 2));\n    n",
        ),
        (
            codes::E1114,
            "gi(gopt(if b { Option::None } else { o }, Option::Some(1)))",
        ),
        (
            codes::E1139,
            "let x = gopt(if b { o } else { Option::None }, true);\n    b",
        ),
        (
            codes::E1114,
            "if b { gopt(if b { Option::None } else { o }, 1) } else { o }",
        ),
        (
            codes::E1129,
            "gopt(match o { Option::Some(x) => { Option::None }, Option::None => { o } }, Point(x: 1, y: 2))",
        ),
    ] {
        let p_src = plain_src(body);
        let t_src = template_src(body);
        let dp = err_m2(&p_src);
        let dt = err_m2(&t_src);
        assert_eq!(dp.code, expected_code, "plain control for `{body}`: {dp:?}");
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
fn concrete_and_symbolic_inferred_option_args_still_accepted() {
    let bodies = [
        "let k1 = gopt(if b { Option::None } else { Option::Some(n) }, 1);\n    n",
        "let k1 = gopt(Option::None, n);\n    n",
        "discard gopt(if b { Option::Some(n) } else { Option::None }, m);\n    n",
    ];
    for body in bodies {
        let p_src = plain_src(body);
        let t_src = template_src(body);
        check_m2(&p_src).unwrap_or_else(|d| panic!("plain control rejected: {body}: {d:?}"));
        check_m2(&t_src).unwrap_or_else(|d| panic!("template rejected: {body}: {d:?}"));
    }
}
