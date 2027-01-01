//! Parity tests for shared statement/condition pure rules in `checker/stmts.rs`:
//! `check_condition_htype`, `check_loop_control_depth`, `check_discard_unit_htype`
//! and `unit_return_operand_error`, used verbatim by the ordinary `Checker` and
//! template precheck.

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

fn repair_texts(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{text}", &source[*start..*end])
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn sources(ret: &str, body: &str) -> (String, String) {
    let arrow = if ret.is_empty() {
        String::new()
    } else {
        format!(" -> {ret}")
    };
    (
        format!(
            "fn side() {{}}\nfn probe(n: Int, b: Bool){arrow} {{\n{body}\n}}\nfn main() {{}}\n"
        ),
        format!(
            "fn side() {{}}\nfn probe<T: Copy>(n: Int, b: Bool, t: T){arrow} {{\n{body}\n}}\nfn main() {{}}\n"
        ),
    )
}

fn assert_pair_ret(label: &str, ret: &str, body: &str, expected_code: &str) {
    let (psrc, gsrc) = sources(ret, body);
    let dp = check_m(&psrc).expect_err(label);
    let dg = check_m(&gsrc).expect_err(label);
    assert_eq!(dp.code, expected_code, "{label}: plain {dp:?}");
    assert_eq!(dg.code, dp.code, "{label}: gen {dg:?}");
    assert_eq!(
        dg.location, dp.location,
        "{label}: location {dg:?} vs {dp:?}"
    );
    assert_eq!(dg.message, dp.message, "{label}: message");
    assert_eq!(dg.reason, dp.reason, "{label}: reason");
    assert_eq!(dg.help, dp.help, "{label}: help");
    assert_eq!(
        repair_texts(&psrc, &dp),
        repair_texts(&gsrc, &dg),
        "{label}: repairs"
    );
}

#[test]
fn condition_type_rule_matches_plain_checker() {
    for (label, body) in [
        (
            "if int literal",
            "    if 1 {\n        return 0;\n    }\n    0",
        ),
        (
            "while int literal",
            "    while 0 {\n        break;\n    }\n    0",
        ),
        (
            "if parenthesised int",
            "    if (n + 1) {\n        return 0;\n    }\n    0",
        ),
        (
            "if negated int",
            "    if -n {\n        return 0;\n    }\n    0",
        ),
    ] {
        assert_pair_ret(label, "Int", body, codes::E1102);
    }
}

#[test]
fn loop_control_depth_rule_matches_plain_checker() {
    for (label, body) in [
        ("bare break", "    break;\n    0"),
        ("bare continue", "    continue;\n    0"),
        (
            "break inside if",
            "    if b {\n        break;\n    }\n    0",
        ),
        (
            "continue inside block",
            "    {\n        continue;\n    }\n    0",
        ),
    ] {
        assert_pair_ret(label, "Int", body, codes::E1110);
    }

    for src in [
        "fn probe(n: Int, b: Bool) -> Int {\n    loop {\n        break;\n    }\n    while b {\n        continue;\n    }\n    n\n}\nfn main() {}\n",
        "fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {\n    loop {\n        if b {\n            continue;\n        }\n        break;\n    }\n    n\n}\nfn main() {}\n",
    ] {
        check_m(src).expect("loop control inside loops is valid in plain and template bodies");
    }
}

#[test]
fn discard_unit_rule_matches_plain_checker() {
    for (label, body) in [
        ("discard unit call", "    discard side();\n    0"),
        (
            "discard parenthesised unit call",
            "    discard (side());\n    0",
        ),
    ] {
        assert_pair_ret(label, "Int", body, codes::E1105);
    }

    for src in [
        "fn probe(n: Int, b: Bool) -> Int {\n    discard n;\n    discard !b;\n    n\n}\nfn main() {}\n",
        "fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {\n    discard n;\n    discard !b;\n    n\n}\nfn main() {}\n",
    ] {
        check_m(src).expect("discarding non-unit values is valid");
    }
}

#[test]
fn unit_return_operand_rule_matches_plain_checker() {
    for (label, ret, body) in [
        ("int return unit call", "Int", "    return side();"),
        (
            "int return parenthesised unit call",
            "Int",
            "    return (side());",
        ),
        ("bool return unit call", "Bool", "    return side();"),
        ("unit return unit call", "", "    return side();\n    0"),
        (
            "unit return parenthesised unit call",
            "",
            "    return (side());\n    0",
        ),
    ] {
        assert_pair_ret(label, ret, body, codes::E1105);
    }
}
