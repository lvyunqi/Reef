//! Explicit `discard expr;` takes a value position, not an implicit
//! statement position: a block, `if` or `match` inside it keeps value rules
//! for nested blocks and branches. Previously `branch_tail_plan` mapped an
//! untyped tail with `ResultUse::Discard` to `Context::Discarded`, which is
//! statement-like, so `discard { { 1 } };`, a diverging first `if` branch
//! followed by a block, and `discard if b { to } else { { let a = to; a } };`
//! in an uncalled template were rejected with `E1112`.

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

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Err { Bad }\nfn g() {}\nfn parse_res(b: Bool) -> Result<Int, Err> { Result::Ok(1) }\n";

#[test]
fn plain_checker_accepts_value_blocks_branches_after_explicit_discard() {
    for body in [
        "discard { 5 };",
        "discard { { let a = 5; a } };",
        "discard { if b { 1 } else { 2 } };",
        "discard if b { { 5 } } else { { 6 } };",
        "discard if b { { let a = 5; a } } else { 2 };",
        "discard if b { return 1; } else { { let a = 5; a } };",
        "discard match Option::Some(1) { Option::Some(v) => { { let a = v; a } }, Option::None => { { let z = 0; z } } };",
    ] {
        let src =
            format!("{PRE}fn probe(b: Bool) -> Int {{\n    {body}\n    0\n}}\nfn main() {{}}\n");
        check_m2(&src).unwrap_or_else(|d| panic!("plain `{body}` should pass: {d:?}"));
    }
}

#[test]
fn explicit_discard_branch_blocks_keep_value_rules_in_uncalled_templates() {
    for body in [
        "discard if b { to } else { { let a = to; a } };",
        "discard if b { return; } else { { let a = to; a } };",
        "discard if b { Option::Some(tv) } else { { let a = to; a } };",
        "discard if b { { let a = to; a } } else { to };",
        "discard { let a = to; a };",
        "discard { if b { to } else { { let a = to; a } } };",
        "discard match to { Option::Some(v) => { to }, Option::None => { { let a = to; a } } };",
    ] {
        let src = format!(
            "{PRE}fn probe<T: Copy>(b: Bool, tv: T, to: Option<T>) {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("uncalled template `{body}` should pass: {d:?}"));
    }
}

#[test]
fn explicit_discard_branch_passes_for_every_copy_substitution() {
    let bodies = [
        "discard if b { tv } else { { let a = tv; a } };",
        "discard if b { to } else { { let a = to; a } };",
        "discard if b { Option::Some(tv) } else { { let a = to; a } };",
        "discard if b { return; } else { { let a = to; a } };",
        "discard if b { { let a = tv; a } } else { tv };",
        "discard { if b { to } else { { let a = to; a } } };",
        "discard match Option::Some(tv) { Option::Some(v) => { to }, Option::None => { { let a = to; a } } };",
    ];
    let subs = [
        ("Int", "1", "Option::Some(2)"),
        ("Bool", "true", "Option::Some(false)"),
        (
            "Point",
            "Point(x: 1, y: 2)",
            "Option::Some(Point(x: 3, y: 4))",
        ),
        (
            "Option<Int>",
            "Option::Some(1)",
            "Option::Some(Option::Some(2))",
        ),
    ];
    for body in bodies {
        for (ct, tv, to) in subs {
            let plain = format!(
                "{PRE}fn probe(b: Bool, tv: {ct}, to: Option<{ct}>) {{\n    {body}\n}}\nfn main() {{\n    probe(true, {tv}, {to});\n}}\n"
            );
            check_m2(&plain).unwrap_or_else(|d| panic!("plain {ct} `{body}` should pass: {d:?}"));
            let tmpl = format!(
                "{PRE}fn probe<T: Copy>(b: Bool, tv: T, to: Option<T>) {{\n    {body}\n}}\nfn main() {{\n    probe(true, {tv}, {to});\n}}\n"
            );
            check_m2(&tmpl).unwrap_or_else(|d| panic!("template {ct} `{body}` should pass: {d:?}"));
        }
    }
}

#[test]
fn explicit_discard_branch_errors_match_plain_checker() {
    let cases = [
        ("discard if b { 1 } else { false };", codes::E1114),
        ("discard if b { n };", codes::E1113),
        ("discard if b { n } else { g() };", codes::E1105),
        ("discard if b { n } else { print(1) };", codes::E1111),
        ("discard if b { n } else { parse_res(b) };", codes::E1131),
        ("discard { let a = 1; };", codes::E1105),
        ("discard if b { n } else { { { n } 5 } };", codes::E1112),
    ];
    for (body, want) in cases {
        let plain = format!("{PRE}fn probe(b: Bool, n: Int) {{\n    {body}\n}}\nfn main() {{}}\n");
        let tmpl = format!(
            "{PRE}fn probe<T: Copy>(b: Bool, n: Int, t: T) {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        let dp = check_m2(&plain).expect_err("plain control must reject");
        let dg = check_m2(&tmpl).expect_err("template must reject");
        assert_eq!(dp.code, want, "plain `{body}`: {dp:?}");
        assert_eq!(dg.code, dp.code, "template `{body}`: {dg:?} vs {dp:?}");
        assert_eq!(
            dg.location, dp.location,
            "`{body}` location: {dg:?} vs {dp:?}"
        );
        assert_eq!(dg.message, dp.message, "`{body}` message: {dg:?} vs {dp:?}");
        assert_eq!(dg.reason, dp.reason, "`{body}` reason: {dg:?} vs {dp:?}");
        assert_eq!(dg.help, dp.help, "`{body}` help: {dg:?} vs {dp:?}");
    }
}

#[test]
fn symbolic_discard_branch_errors_keep_their_codes() {
    let cases = [
        ("discard if b { tv } else { g() };", codes::E1105),
        ("discard if b { tv } else { print(1) };", codes::E1111),
        ("discard if b { to } else { parse_res(b) };", codes::E1131),
        ("discard if b { tv } else { { { tv } 5 } };", codes::E1112),
    ];
    for (body, want) in cases {
        let tmpl = format!(
            "{PRE}fn probe<T: Copy>(b: Bool, tv: T, to: Option<T>) {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        let d = check_m2(&tmpl).expect_err("template must reject");
        assert_eq!(d.code, want, "`{body}`: {d:?}");
    }
}
