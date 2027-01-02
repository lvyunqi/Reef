//! Regression tests for deferred template-argument diagnostics.
//!
//! A call may defer several position-dependent argument errors before its
//! callee type parameter is inferred. Resolving an earlier `E1021` (bare
//! `Option::None`) after inference must not discard a later deferred error
//! such as `print(1)` (`E1111`) that still fails.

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

const PRE: &str = concat!(
    "fn first<U: Copy>(a: U, b: U, c: U) -> U {\n",
    "    a\n",
    "}\n",
    "fn pair<U: Copy>(a: U, b: U) -> U {\n",
    "    a\n",
    "}\n",
    "fn quad<U: Copy>(a: U, b: U, c: U, d: U) -> U {\n",
    "    a\n",
    "}\n",
);

#[test]
fn e1021_resolution_does_not_swallow_later_deferred_print_error() {
    // Reviewer's case: argument 0 defers E1021, argument 1 defers E1111
    // (`print(1)`), argument 2 fixes `U = Option<T>` symbolically.
    let src = format!(
        "{PRE}fn bad<T: Copy>(x: T) -> Option<T> {{\n    first(Option::None, print(1), Option::Some(x))\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("deferred E1111 must not be swallowed");
    assert_eq!(d.code, codes::E1111, "{d:?}");

    // Same template instantiated with Int in main: deferred recheck also runs
    // during monomorphization and reports E1111.
    let called = format!(
        "{PRE}fn bad<T: Copy>(x: T) -> Option<T> {{\n    first(Option::None, print(1), Option::Some(x))\n}}\nfn main() {{\n    let _ = bad(1);\n}}\n"
    );
    let dc = check_m2(&called).expect_err("instantiated call must also reject");
    assert_eq!(dc.code, codes::E1111, "{dc:?}");
}

#[test]
fn deferred_errors_stay_in_source_order_after_inference() {
    let cases = [
        (
            "quad(print(10), print(20), Option::None, Option::Some(x))",
            0,
        ),
        (
            "quad(Option::None, print(20), print(30), Option::Some(x))",
            0,
        ),
        (
            "quad(print(30), Option::None, print(10), Option::Some(x))",
            0,
        ),
    ];
    for (expr, expected_print) in cases {
        let src =
            format!("{PRE}fn bad<T: Copy>(x: T) -> Option<T> {{\n    {expr}\n}}\nfn main() {{}}\n");
        let body_line = src
            .lines()
            .find(|l| l.trim_start().starts_with("quad("))
            .expect("call line present");
        let expected_col = body_line
            .match_indices("print(")
            .nth(expected_print)
            .map(|(idx, _)| u64::try_from(idx + 1).expect("column fits in u64"))
            .expect("expected print occurrence");
        let d = check_m2(&src).expect_err("case must fail");
        assert_eq!(d.code, codes::E1111, "`{expr}`: {d:?}");
        assert_eq!(
            d.location.column, expected_col,
            "deferred error must be the earliest remaining one in source order for `{expr}`: {d:?}"
        );
    }

    let none_only = format!(
        "{PRE}fn bad<T: Copy>(x: T) -> Option<T> {{\n    pair(Option::None, Option::None)\n}}\nfn main() {{}}\n"
    );
    assert_eq!(
        check_m2(&none_only)
            .expect_err("two Nones cannot infer U")
            .code,
        codes::E1138
    );
}

#[test]
fn deferred_none_still_resolves_when_no_other_deferred_error_remains() {
    let ok = format!(
        "{PRE}fn good<T: Copy>(x: T) -> Option<T> {{\n    first(Option::None, Option::Some(x), Option::Some(x))\n}}\nfn main() {{}}\n"
    );
    check_m2(&ok).expect("E1021 resolved by Option<T> inference must pass");

    let two_nones = format!(
        "{PRE}fn good<T: Copy>(x: T) -> Option<T> {{\n    first(Option::None, Option::None, Option::Some(x))\n}}\nfn main() {{}}\n"
    );
    check_m2(&two_nones).expect("all E1021 deferrals resolved by Option<T> must pass");
}
