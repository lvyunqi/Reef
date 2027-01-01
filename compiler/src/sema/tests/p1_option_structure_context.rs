//! Regression tests for two high-priority `Option` context bugs in template
//! precheck:
//! - P1-01: nested `Option` tails such as `Option::Some(Option::None)` lost
//!   their outer `Option` shape because `Option::None` is `TypeState::Pending`,
//!   letting `if b { Option::Some(Option::None) } else { x }` (`x: T`) pass in
//!   an `-> Option<Option<T>>` template when uncalled.
//! - P1-02: `match` scrutinees were pre-checked with the outer result
//!   position's `Option` element context, so `let result: Option<T> = match
//!   Option::Some(1) { ... }` demanded that the scrutinee's `1` be `T` and
//!   reported a false `E1137`.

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
    check_m2(source).expect_err("expected template to be rejected at definition")
}

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "fn id_g<U: Copy>(v: U) -> U { v }\n",
);

#[test]
fn p1_01_nested_option_some_none_branch_against_t_is_rejected_uncalled() {
    let bodies = [
        "if b { Option::Some(Option::None) } else { x }",
        "if b { x } else { Option::Some(Option::None) }",
        "(if b { (Option::Some(Option::None)) } else { (x) })",
        "if b { let y = 1; Option::Some(Option::None) } else { x }",
        "match o { Option::Some(v) => { Option::Some(Option::None) }, Option::None => { x } }",
        "match o { Option::Some(v) => { x }, Option::None => { Option::Some(Option::None) } }",
    ];
    for body in bodies {
        let wrappers = [
            format!(
                "fn f<T: Copy>(x: T, b: Bool, o: Option<T>) -> Option<Option<T>> {{ {body} }}\nfn main() {{}}\n"
            ),
            format!(
                "fn f<T: Copy>(x: T, b: Bool, o: Option<T>) -> Option<Option<T>> {{ return {body}; }}\nfn main() {{}}\n"
            ),
            format!(
                "fn f<T: Copy>(x: T, b: Bool, o: Option<T>) -> Option<Option<T>> {{ let r: Option<Option<T>> = {body}; r }}\nfn main() {{}}\n"
            ),
            format!(
                "fn f<T: Copy>(x: T, b: Bool, o: Option<T>) -> Option<Option<T>> {{ let r = {body}; r }}\nfn main() {{}}\n"
            ),
        ];
        for (idx, src_body) in wrappers.into_iter().enumerate() {
            let src = format!("{PRE}{src_body}");
            let d = err_m2(&src);
            let expected = if idx == 3 { codes::E1021 } else { codes::E1137 };
            assert_eq!(d.code, expected, "body={body}, src={src}: {d:?}");
        }
    }
}

#[test]
fn p1_01_other_concrete_branch_against_nested_option_shape_is_rejected() {
    let cases = [
        "fn f<T: Copy>(o: Option<T>, b: Bool) -> Option<Option<T>> { if b { Option::Some(Option::None) } else { Option::Some(1) } }",
        "fn f<T: Copy>(o: Option<T>, b: Bool) -> Option<T> { if b { Option::Some(Option::None) } else { o } }",
        "fn f<T: Copy>(x: T, b: Bool) -> Option<Option<Option<T>>> { if b { x } else { Option::Some(Option::Some(Option::None)) } }",
    ];
    for decl in cases {
        for tail in ["fn main() {}", "fn main() { discard f(1, true); }"] {
            if decl.contains("o: Option<T>, b: Bool") && tail.contains("f(1,") {
                continue;
            }
            let src = format!("{PRE}{decl}\n{tail}\n");
            assert!(
                check_m2(&src).is_err(),
                "mismatched nested Option branch must fail: {src}"
            );
        }
    }
}

#[test]
fn p1_01_triple_nested_option_shape_against_t_is_rejected() {
    for body in [
        "if b { Option::Some(Option::Some(Option::None)) } else { x }",
        "if b { x } else { Option::Some(Option::Some(Option::None)) }",
    ] {
        let src = format!(
            "{PRE}fn f<T: Copy>(x: T, b: Bool) -> Option<Option<Option<T>>> {{ {body} }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "body={body}, src={src}: {d:?}");
    }
}

#[test]
fn p1_01_legal_nested_option_branches_still_pass_for_all_instantiations() {
    let calls_3 = "fn main() {\n    discard f(1, true, Option::Some(Option::Some(2)));\n    discard f(true, false, Option::None);\n    discard f(Point(x: 1, y: 2), true, Option::Some(Option::None));\n}\n";
    let calls_2 = "fn main() {\n    discard f(1, true);\n    discard f(true, false);\n    discard f(Point(x: 1, y: 2), true);\n}\n";
    let calls_1 = "fn main() {\n    discard f(1);\n    discard f(true);\n    discard f(Point(x: 1, y: 2));\n}\n";
    let cases = [
        (
            "fn f<T: Copy>(x: T, b: Bool, oo: Option<Option<T>>) -> Option<Option<T>> { if b { Option::Some(Option::None) } else { oo } }",
            calls_3,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool, oo: Option<Option<T>>) -> Option<Option<T>> { if b { oo } else { Option::Some(Option::None) } }",
            calls_3,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> Option<Option<T>> { if b { Option::Some(Option::Some(x)) } else { Option::Some(Option::None) } }",
            calls_2,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> Option<Option<T>> { if b { Option::Some(Option::None) } else { Option::Some(Option::Some(x)) } }",
            calls_2,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool, oo: Option<Option<T>>) -> Option<Option<T>> { if b { Option::None } else { oo } }",
            calls_3,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool, oo: Option<Option<T>>) -> Option<Option<T>> { let r: Option<Option<T>> = if b { Option::Some(Option::None) } else { oo }; r }",
            calls_3,
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool, oo: Option<Option<T>>) -> Option<Option<T>> { return if b { Option::Some(Option::None) } else { oo }; }",
            calls_3,
        ),
        (
            "fn f<T: Copy>(x: T) -> Option<Option<T>> { Option::Some(Option::None) }",
            calls_1,
        ),
        (
            "fn f<T: Copy>(x: T, o: Option<T>) -> Option<Option<T>> { match o { Option::Some(v) => { Option::Some(Option::Some(v)) }, Option::None => { Option::Some(Option::None) } } }",
            "fn main() {\n    discard f(1, Option::Some(2));\n    discard f(true, Option::None);\n}\n",
        ),
    ];
    for (decl, main_fn) in cases {
        for tail in ["fn main() {}\n", main_fn] {
            let src = format!("{PRE}{decl}\n{tail}");
            check_m2(&src).unwrap_or_else(|d| {
                panic!(
                    "legal nested Option template failed {}: {d:?}\n{src}",
                    d.code
                )
            });
        }
    }
}

#[test]
fn p1_02_match_scrutinee_is_independent_of_outer_option_t_result_context() {
    let legal = [
        "fn wrap<T: Copy>(x: T) -> Option<T> {\n    let result: Option<T> = match Option::Some(1) {\n        Option::Some(n) => { let k = n; let _ = k; Option::Some(x) },\n        Option::None => { Option::None },\n    };\n    result\n}",
        "fn wrap<T: Copy>(x: T) -> Option<T> {\n    match Option::Some(1) {\n        Option::Some(n) => { Option::Some(x) },\n        Option::None => { Option::None },\n    }\n}",
        "fn wrap<T: Copy>(x: T) -> Option<Option<T>> {\n    let result: Option<Option<T>> = match Option::Some(true) {\n        Option::Some(n) => { Option::Some(Option::Some(x)) },\n        Option::None => { Option::None },\n    };\n    result\n}",
        "fn wrap<T: Copy>(x: T) -> Option<T> {\n    let result: Option<T> = match Option::Some(Point(x: 1, y: 2)) {\n        Option::Some(n) => { let z = n.x; Option::Some(x) },\n        Option::None => { Option::None },\n    };\n    result\n}",
        "fn wrap<T: Copy>(x: T) -> Option<T> {\n    return match Option::Some(1) {\n        Option::Some(n) => { Option::Some(x) },\n        Option::None => { Option::None },\n    };\n}",
    ];
    for decl in legal {
        for tail in [
            "fn main() {}",
            "fn main() { discard wrap(true); discard wrap(5); discard wrap(Point(x: 0, y: 1)); }",
        ] {
            let src = format!("{PRE}{decl}\n{tail}\n");
            check_m2(&src).unwrap_or_else(|d| {
                panic!("legal scrutinee template failed {}: {d:?}\n{src}", d.code)
            });
        }
    }
}

#[test]
fn p1_02_scrutinee_bare_option_none_still_reports_e1021_like_plain_checker() {
    let gen_src = format!(
        "{PRE}fn f<T: Copy>(x: T) -> Option<T> {{\n    let result: Option<T> = match Option::None {{\n        Option::Some(n) => {{ Option::Some(x) }},\n        Option::None => {{ Option::None }},\n    }};\n    result\n}}\nfn main() {{}}\n"
    );
    let plain = format!(
        "{PRE}fn f(x: Int) -> Option<Int> {{\n    let result: Option<Int> = match Option::None {{\n        Option::Some(n) => {{ Option::Some(x) }},\n        Option::None => {{ Option::None }},\n    }};\n    result\n}}\nfn main() {{}}\n"
    );
    let dg = err_m2(&gen_src);
    let dp = err_m2(&plain);
    assert_eq!(dg.code, dp.code, "code: {dg:?} vs {dp:?}");
    assert_eq!(dp.code, codes::E1021, "{dp:?}");
}
