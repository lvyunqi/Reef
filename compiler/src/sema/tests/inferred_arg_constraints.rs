//! Post-inference parameter constraint validation for template calls.
//!
//! Once a template call's type parameter `U` is inferred (to either a concrete
//! type or a caller-template type such as `T` or `Option<T>`), every argument
//! position mentioning `U` must satisfy its substituted parameter type. In
//! particular, resolving deferred `E1021` errors on some arguments must not
//! skip sibling arguments, and symbolic `U` substitutions must validate
//! context-pending `Option` branch joins that were deferred before `U` was known.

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
    "fn choose<U: Copy>(o: Option<U>, a: U, b: U) -> U { b }\n",
    "fn choose_end<U: Copy>(a: U, b: U, o: Option<U>) -> U { a }\n",
    "fn take<U: Copy>(o: Option<U>, d: U) -> U { d }\n",
    "fn pair_u<U: Copy>(a: U, b: U) -> U { b }\n",
);

fn template_source(params: &str, ret_ty: &str, body: &str, main_body: &str) -> String {
    format!(
        "{PRELUDE}fn probe<T: Copy>({params}) -> {ret_ty} {{\n    {body}\n}}\nfn main() {{\n    {main_body}\n}}\n"
    )
}

fn plain_source(params: &str, ret_ty: &str, body: &str) -> String {
    format!("{PRELUDE}fn probe({params}) -> {ret_ty} {{\n    {body}\n}}\nfn main() {{}}\n")
}

#[test]
fn resolved_deferred_argument_does_not_skip_sibling_mismatches() {
    // `U` is inferred as `Option<Int>` from the `Option::Some(1)` sibling so
    // `Option::None` in a bare `U` slot is a deferred `E1021` that resolves under
    // `rep = Option<Int>`. Sibling `if flag { Option::None } else { o }` must
    // still be checked against `Option<Option<Int>>` (`o` is `Option<Int>`).
    let cases = [
        (
            "x: T, flag: Bool, o: Option<Int>",
            "x: Int, flag: Bool, o: Option<Int>",
            "choose(if flag { Option::None } else { o }, Option::None, Option::Some(1))",
        ),
        (
            "x: Bool, flag: Bool, o: Option<Int>",
            "x: Bool, flag: Bool, o: Option<Int>",
            "choose_end(Option::None, Option::Some(1), if flag { Option::None } else { o })",
        ),
    ];
    for (tmpl_params, plain_params, body) in cases {
        let dt = err_m2(&template_source(
            tmpl_params,
            "Option<Int>",
            body,
            "discard probe(1, true, Option::Some(2));",
        ));
        let dp = err_m2(&plain_source(plain_params, "Option<Int>", body));
        assert_eq!(
            dt.code,
            codes::E1114,
            "unexpected code for `{body}`: {dt:?}"
        );
        assert_eq!(dt.code, dp.code, "code parity: {dt:?} vs {dp:?}");
        assert_eq!(dt.message, dp.message, "message parity: {dt:?} vs {dp:?}");
        assert_eq!(
            dt.location.line, dp.location.line,
            "line parity: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "column parity: {dt:?} vs {dp:?}"
        );
    }

    // Valid sibling under the resolved `Option<Option<Int>>` context passes.
    check_m2(&template_source(
        "x: T, flag: Bool, oo: Option<Option<Int>>",
        "Option<Int>",
        "choose(if flag { Option::None } else { oo }, Option::None, Option::Some(1))",
        "discard probe(1, true, Option::Some(Option::Some(2)));",
    ))
    .expect("valid resolved Option branch must pass");
}

#[test]
fn symbolic_inferred_call_verifies_argument_context_constraints() {
    // `U` is inferred symbolically as `Option<T>` from `Option::Some(x)`; the
    // `Option<U>` argument (`Option<Option<T>>`) must reject an `else` branch
    // of concrete `Option<Int>`. Previously `inf.symbolic` skipped all
    // post-inference argument checks and this template was accepted when uncalled.
    let bad_cases = [
        (
            "x: T, flag: Bool, o: Option<Int>",
            "Option<T>",
            "take(if flag { Option::None } else { o }, Option::Some(x))",
        ),
        (
            "x: T, flag: Bool, o: Option<Int>, m: Bool",
            "Option<T>",
            "take(match m { true => { if flag { Option::None } else { o } }, false => { Option::None } }, Option::Some(x))",
        ),
    ];
    for (params, ret_ty, body) in bad_cases {
        let dt = err_m2(&template_source(params, ret_ty, body, ""));
        assert_eq!(
            dt.code,
            codes::E1137,
            "unexpected symbolic code for `{body}`: {dt:?}"
        );
        assert!(
            !dt.message.contains("__reef_defer"),
            "internal sentinel leaked in `{dt:?}`"
        );

        // The concrete instantiation counterpart (outer `T` fixed to `Int`)
        // reports its mismatch at the exact same tail location.
        let plain_params = params.replace(": T", ": Int");
        let plain_ret = ret_ty.replace('T', "Int");
        let dp = err_m2(&plain_source(&plain_params, &plain_ret, body));
        assert_eq!(
            dt.location.line, dp.location.line,
            "line parity: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "column parity: {dt:?} vs {dp:?}"
        );

        // Triggering monomorphization from `main` must also fail (never
        // silently codegen a program rejected under `T = Int`).
        assert!(
            check_m2(&template_source(
                params,
                ret_ty,
                body,
                "let x = 1; discard probe(x, true, Option::Some(2));",
            ))
            .is_err(),
            "called template `{body}` must fail"
        );
    }
}

#[test]
fn valid_symbolic_and_concrete_inferred_arguments_still_pass() {
    let ok_cases = [
        ("x: T, o: Option<T>", "T", "take(o, x)"),
        (
            "x: T, flag: Bool",
            "T",
            "take(if flag { Option::None } else { Option::Some(x) }, x)",
        ),
        (
            "x: T, flag: Bool, oo: Option<Option<T>>",
            "Option<T>",
            "take(if flag { Option::None } else { oo }, Option::Some(x))",
        ),
        (
            "x: T, oo: Option<Option<T>>",
            "Option<T>",
            "take(oo, Option::Some(x))",
        ),
        ("x: T", "Option<T>", "pair_u(Option::None, Option::Some(x))"),
    ];
    for (params, ret_ty, body) in ok_cases {
        let src = template_source(params, ret_ty, body, "");
        check_m2(&src).unwrap_or_else(|d| panic!("valid case `{body}` must pass: {d:?}"));
    }
}
