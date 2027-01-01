//! Parity tests for the shared non-function callee resolution rule
//! (`non_function_callee_error`) and non-template call arity rule
//! (`check_plain_call_arity`) in `checker/exprs.rs`, used verbatim by
//! `Checker::check_call` and template precheck (`check_plain_call_concrete`
//! and `check_call_bound` in `generic/concrete.rs` / `generic/expr.rs`).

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

/// Builds a plain function `probe` and a template `probe<T: Copy>` with
/// identical body lines (only the signature line differs, so error line and
/// column positions match verbatim) and asserts identical diagnostics.
fn assert_pair_parity(label: &str, pre: &str, body_lines: &str, expected_code: &str) {
    let psrc =
        format!("{pre}fn probe(n: Int, b: Bool) -> Int {{\n{body_lines}\n}}\nfn main() {{}}\n");
    let gsrc = format!(
        "{pre}fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {{\n{body_lines}\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&psrc).expect_err(label);
    let dg = check_m2(&gsrc).expect_err(label);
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
fn non_function_callee_errors_match_plain_checker() {
    let pre = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant Color { Red, Rgb(Int) }\n",
        "fn take(x: Int) -> Int { x }\n",
        "fn zero() -> Int { 0 }\n",
    );
    for (label, expected_code, lines) in [
        ("record empty call", codes::E1115, "    Point()"),
        ("record one positional arg", codes::E1120, "    Point(1)"),
        (
            "record two positional args",
            codes::E1120,
            "    Point(1, 2)",
        ),
        ("record wrapped arg", codes::E1120, "    Point((1))"),
        (
            "record call in let init",
            codes::E1115,
            "    let r = Point();\n    0",
        ),
        ("user variant call", codes::E1018, "    Color(1)"),
        ("unknown function", codes::E1002, "    missing_fn(1)"),
        (
            "unknown function in if cond",
            codes::E1002,
            "    if missing_fn() { return 1; }\n    0",
        ),
        (
            "unknown function in return",
            codes::E1002,
            "    return missing_fn();\n    0",
        ),
        ("bool local tail", codes::E1007, "    b()"),
        ("int local tail", codes::E1007, "    n()"),
        (
            "int local in let init",
            codes::E1007,
            "    let x = n();\n    x",
        ),
        (
            "int local in if cond",
            codes::E1007,
            "    if n() { return 1; }\n    0",
        ),
        (
            "int local in return",
            codes::E1007,
            "    return n();\n    0",
        ),
        ("bool local in operand", codes::E1007, "    b() + 1"),
    ] {
        assert_pair_parity(label, pre, lines, expected_code);
    }
}

#[test]
fn plain_call_arity_errors_match_template_precheck() {
    let pre = concat!("fn take(x: Int) -> Int { x }\n", "fn zero() -> Int { 0 }\n",);
    for (label, lines) in [
        ("zero args for 1-param fn", "    take()"),
        ("two args for 1-param fn", "    take(1, 2)"),
        ("extra args for 0-param fn", "    zero(1)"),
        ("parenthesised call", "    (take(1, 2))"),
        ("in let init", "    let v = take();\n    v"),
        ("in if cond", "    if take() { return 1; }\n    0"),
        ("in return", "    return take();\n    0"),
        ("in binary operand", "    take() + 1"),
    ] {
        assert_pair_parity(label, pre, lines, codes::E1103);
    }
}

#[test]
fn symbolic_t_local_callee_reports_symbolic_e1007() {
    let t_local = "fn f<T: Copy>(t: T) -> Int {\n    t()\n}\nfn main() {}\n";
    let d = check_m2(t_local).expect_err("T local call must fail");
    assert_eq!(d.code, codes::E1007, "{d:?}");

    let t_let = "fn f<T: Copy>(t: T) -> Int {\n    let u = t;\n    u()\n}\nfn main() {}\n";
    let d2 = check_m2(t_let).expect_err("T-inferred local call must fail");
    assert_eq!(d2.code, codes::E1007, "{d2:?}");
}
