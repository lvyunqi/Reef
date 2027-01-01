//! Parity tests for the shared non-binding variable reference rule
//! (`non_local_variable_error`) and unary operand type rule
//! (`check_unary_operand_htype`) in `checker/stmts.rs`, used verbatim by
//! `Checker` (`infer_variable`, `infer_unary`) and template precheck
//! (`check_var_reference_bound` in `generic/bindings.rs` and
//! `check_concrete_unary_htype` in `generic/concrete.rs`).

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

fn assert_pair(label: &str, pre: &str, lines: &str, expected_code: &str) {
    let psrc = format!("{pre}fn probe(n: Int, b: Bool) -> Int {{\n{lines}\n}}\nfn main() {{}}\n");
    let gsrc = format!(
        "{pre}fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {{\n{lines}\n}}\nfn main() {{}}\n"
    );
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
fn non_local_variable_errors_match_plain_checker() {
    let pre = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant Color { Red, Rgb(Int) }\n",
    );
    for (label, code, lines) in [
        ("record bare", codes::E1121, "    Point"),
        (
            "record in let init",
            codes::E1121,
            "    let x = Point;\n    0",
        ),
        (
            "record in if cond",
            codes::E1121,
            "    if Point { return 1; }\n    0",
        ),
        ("record in return", codes::E1121, "    return Point;\n    0"),
        ("variant bare", codes::E1018, "    Color"),
        (
            "variant in let init",
            codes::E1018,
            "    let c = Color;\n    0",
        ),
        ("undefined bare", codes::E1001, "    missing_name"),
        (
            "undefined in let init",
            codes::E1001,
            "    let x = missing_name;\n    0",
        ),
        (
            "undefined in if cond",
            codes::E1001,
            "    if missing_name { return 1; }\n    0",
        ),
        (
            "undefined in return",
            codes::E1001,
            "    return missing_name;\n    0",
        ),
        ("undefined in operand", codes::E1001, "    missing_name + 1"),
    ] {
        assert_pair(label, pre, lines, code);
    }
}

#[test]
fn local_binding_still_wins_over_record_name_positive() {
    // Both `Checker::infer_variable` and template precheck check local scope
    // before falling through to the shared non-local helper.
    let pre = "record Point { x: Int, y: Int }\n";
    let ok_plain = format!(
        "{pre}fn probe(n: Int) -> Int {{\n    let Point = 42;\n    Point\n}}\nfn main() {{}}\n"
    );
    let ok_gen = format!(
        "{pre}fn probe<T: Copy>(n: Int, t: T) -> Int {{\n    let Point = 42;\n    Point\n}}\nfn main() {{}}\n"
    );
    check_m(&ok_plain).expect("local Point in plain function must pass");
    check_m(&ok_gen).expect("local Point in template must pass");
    assert_pair(
        "mismatching local Point still fails on type not E1121",
        pre,
        "    let Point = true;\n    Point",
        codes::E1101,
    );
}

#[test]
fn unary_operand_type_errors_match_plain_checker() {
    let pre = "";
    for (label, lines) in [
        ("negate bool tail", "    -b"),
        ("negate int literal plus bool", "    -true"),
        ("not int tail", "    !n"),
        ("not parenthesised int", "    !(n)"),
        ("negate parenthesised bool", "    -(b)"),
        ("negate in let init", "    let x = -b;\n    x"),
        ("not in if cond", "    if !n { return 1; }\n    0"),
        ("negate in return", "    return -b;\n    0"),
        ("not in operand", "    !n + 1"),
        ("negate nested unary", "    -(-b)"),
    ] {
        assert_pair(label, pre, lines, codes::E1104);
    }
}

#[test]
fn unary_operand_on_t_keeps_copy_bound_error() {
    let src = "fn f<T: Copy>(t: T) -> Int {\n    -t\n}\nfn main() {}\n";
    let d = check_m(src).expect_err("negating T must fail");
    assert_eq!(d.code, codes::E1137, "{d:?}");
}
