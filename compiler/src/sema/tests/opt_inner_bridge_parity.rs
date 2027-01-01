//! Regression tests for keeping branch and block tails with an active
//! `OptInnerCtx` (`expected_option_inner`) on the precheck symbolic walker
//! instead of `PlainBridge`, so sibling `Option<T>` branches supply their
//! `Option` element context to `Option::None` tails without a false `E1021`.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = concat!(
    "fn tag(n: Int) -> Int { n }\n",
    "fn tag_b(n: Int) -> Tag { if n > 0 { Tag::Pos } else { Tag::Zero } }\n",
);

#[test]
fn sibling_option_t_branch_supplies_container_for_option_none_in_match_and_if() {
    let bodies = [
        "let chosen = match tag(n) { 0 => { f }, 1 => { Option::Some(t) }, _ => { Option::None } };\n    match chosen {\n        Option::Some(v) => { v },\n        Option::None => { t },\n    }",
        "let chosen = if b { f } else { Option::None };\n    match chosen {\n        Option::Some(v) => { v },\n        Option::None => { t },\n    }",
        "let chosen: Option<T> = match tag(n) { 0 => { f }, _ => { Option::None } };\n    match chosen {\n        Option::Some(v) => { v },\n        Option::None => { t },\n    }",
    ];
    for body in bodies {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, f: Option<T>, n: Int, b: Bool) -> T {{\n    {body}\n}}\nfn main() {{ print(outer(1, Option::Some(2), 0, true)); print(outer(true, Option::None, 1, false)); discard outer(3, Option::None, 2, true); }}\n"
        );
        check_m(&src).unwrap_or_else(|d| {
            panic!(
                "expected sibling Option<T> to supply context, got {} {}: {src}",
                d.code, d.message
            )
        });
    }
}

#[test]
fn genuine_unresolved_option_none_still_reports_e1021() {
    for body in [
        "let a: Int = if b { t } else { Option::None };\n    a",
        "let x = match n { 0 => { Option::None }, _ => { Option::None } };\n    match x { Option::Some(v) => { v }, Option::None => { t } }",
        "let a = if b { 1 } else { Option::None };\n    a",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, n: Int, b: Bool) -> Int {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        let d = check_m(&src).expect_err("genuinely untyped Option::None must still fail");
        assert_eq!(d.code, codes::E1021, "body={body}: {d:?}");
    }
}

#[test]
fn wrong_concrete_option_branch_still_rejected_with_e1101() {
    let src = format!(
        "{PRE}fn outer<T: Copy>(t: T, f: Option<T>, n: Int) -> T {{\n    let chosen: Option<T> = match n {{ 0 => {{ f }}, _ => {{ Option::Some(1) }} }};\n    match chosen {{ Option::Some(v) => {{ v }}, Option::None => {{ t }} }}\n}}\nfn main() {{}}\n"
    );
    let d = check_m(&src).expect_err("Int payload for T element must be rejected");
    assert!(
        matches!(d.code, codes::E1101 | codes::E1137 | codes::E1139),
        "got {d:?}"
    );
}
