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

const PRE: &str = "fn tag(n: Int) -> Int { n }\n";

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

#[test]
fn option_some_missing_payload_e1017_location_matches_plain_checker() {
    let pre = "fn gp(p: Option<Int>) -> Int { 0 }\n";
    let body = "    gp(Option::Some());\n    0\n";
    let psrc = format!("{pre}fn probe() -> Int {{\n{body}}}\nfn main() {{}}\n");
    let gsrc = format!("{pre}fn probe<T: Copy>(t: T) -> Int {{\n{body}}}\nfn main() {{}}\n");
    let dp = check_m(&psrc).expect_err("plain rejects Option::Some()");
    let dg = check_m(&gsrc).expect_err("template rejects Option::Some()");
    assert_eq!(dp.code, codes::E1017, "{dp:?}");
    assert_eq!(dg.code, dp.code, "{dg:?}");
    assert_eq!(dg.location, dp.location, "{dg:?} vs {dp:?}");
    assert_eq!(dg.message, dp.message);
}

#[test]
fn callee_option_param_argument_checks_survive_outer_bridge_skip() {
    let pre = "fn take_opt<T: Copy>(x: T, o: Option<Int>) -> Int { 0 }\nfn take_opt_plain(x: Int, o: Option<Int>) -> Int { 0 }\n";
    let bodies = [
        "take_opt(t, Option::Some(true))",
        "take_opt(t, Option::None(1))",
    ];
    for body in bodies {
        let psrc = format!(
            "{pre}fn probe() -> Int {{\n    {}\n}}\nfn main() {{}}\n",
            body.replace("take_opt(", "take_opt_plain(")
                .replace("t,", "1,")
        );
        let gsrc =
            format!("{pre}fn probe<T: Copy>(t: T) -> Int {{\n    {body}\n}}\nfn main() {{}}\n");
        let dp = check_m(&psrc).expect_err("plain rejects bad Option<Int> argument");
        let dg = check_m(&gsrc).expect_err("template rejects bad Option<Int> argument");
        assert_eq!(dg.code, dp.code, "body={body}: {dg:?} vs {dp:?}");
        assert_eq!(dg.location, dp.location, "body={body}: {dg:?} vs {dp:?}");
    }

    let empty_body = "take_opt(t, Option::Some())";
    let psrc = format!(
        "{pre}fn probe() -> Int {{\n    {}\n}}\nfn main() {{}}\n",
        empty_body
            .replace("take_opt(", "take_opt_plain(")
            .replace("t,", "1,")
    );
    let gsrc =
        format!("{pre}fn probe<T: Copy>(t: T) -> Int {{\n    {empty_body}\n}}\nfn main() {{}}\n");
    let dp = check_m(&psrc).expect_err("plain rejects missing payload");
    let dg = check_m(&gsrc).expect_err("template rejects missing payload");
    assert_eq!(dp.code, codes::E1017, "{dp:?}");
    assert_eq!(dg.code, dp.code, "{dg:?}");
    assert_eq!(dg.location, dp.location, "{dg:?} vs {dp:?}");
}
