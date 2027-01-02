//! Regression tests for nested `if`/`match`/block branch-tail `Option<T>` vs `T`
//! joins in definition-site template precheck.
//!
//! An inner `if` or `match` whose branches are all `Option::None` has type state
//! `Pending`. Previously `contextual_option_tail_type` only looked through
//! `Paren`, completing `Block` tails and `Option` constructors, so a nested
//! `if`/`match` tail stayed out of `branch_tail_types` and hid its known outer
//! `Option<...>` shape from sibling tails of type `T`.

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

fn err_code(source: &str) -> &'static str {
    check_m2(source)
        .expect_err("template must be rejected")
        .code
}

const PRE: &str =
    "fn bad<T: Copy>(x: T, b: Bool, c: Bool, o: Option<T>, to: Option<T>) -> Option<T> {\n";

#[test]
fn nested_branch_none_shape_conflicts_with_t_tail() {
    let bodies = [
        "if b { if c { Option::None } else { Option::None } } else { x }",
        "if b { if c { Option::None } else { x } } else { Option::None }",
        "if b { if c { x } else { Option::None } } else { Option::None }",
        "if b { { if c { Option::None } else { Option::None } } } else { x }",
        "if b { (if c { Option::None } else { Option::None }) } else { x }",
        "if b { match o { Option::Some(v) => { Option::None }, Option::None => { Option::None } } } else { x }",
        "match o { Option::Some(v) => { if c { Option::None } else { Option::None } }, Option::None => { x } }",
        "match o { Option::Some(v) => { Option::None }, Option::None => { if c { Option::None } else { x } } }",
        "if b { if c { Option::None } else { Option::Some(x) } } else { x }",
    ];
    let wrappers: [fn(&str) -> String; 3] = [
        |body| format!("    {body}\n"),
        |body| format!("    return {body};\n"),
        |body| format!("    let v: Option<T> = {body};\n    v\n"),
    ];
    for body in bodies {
        for wrap in &wrappers {
            let src = format!("{PRE}{}\n}}\nfn main() {{}}\n", wrap(body));
            assert_eq!(err_code(&src), codes::E1137, "body={body}: {src}");
        }
        // Called template must also be rejected.
        let called = format!(
            "{PRE}    {body}\n}}\nfn main() {{ discard bad(1, true, false, Option::None, Option::None); }}\n"
        );
        assert!(
            check_m2(&called).is_err(),
            "called template must fail: {body}"
        );
    }
}

#[test]
fn nested_branch_legal_option_combinations_still_pass() {
    let bodies = [
        "if b { if c { Option::None } else { Option::None } } else { to }",
        "if b { if c { Option::None } else { Option::Some(x) } } else { to }",
        "if b { { if c { Option::None } else { Option::None } } } else { Option::Some(x) }",
        "if b { match o { Option::Some(v) => { Option::None }, Option::None => { Option::Some(x) } } } else { to }",
        "match o { Option::Some(v) => { if c { Option::None } else { Option::None } }, Option::None => { to } }",
    ];
    for body in bodies {
        let src = format!(
            "{PRE}    {body}\n}}\nfn main() {{ discard bad(1, true, false, Option::None, Option::None); }}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("legal body must pass `{body}`: {d:?}"));
    }
}
