//! Parity tests for the shared `return expr;` type-mismatch rule
//! (`return_operand_mismatch` in `checker/stmts.rs`) used by both the
//! ordinary `Checker` and template precheck (`return_mismatch_help`).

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

fn assert_return_parity(ret_ty: &str, tail: &str, body: &str) {
    let psrc = format!(
        "fn u() {{}}\nfn probe(n: Int, b: Bool) -> {ret_ty} {{\n{body}\n    {tail}\n}}\nfn main() {{}}\n"
    );
    let gsrc = format!(
        "fn u() {{}}\nfn probe<T: Copy>(n: Int, b: Bool, t: T) -> {ret_ty} {{\n{body}\n    t\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&psrc).expect_err("plain return probe must fail");
    let dg = check_m2(&gsrc).expect_err("template return probe must fail");
    assert_eq!(dg.code, dp.code, "body={body}: {dg:?} vs {dp:?}");
    assert_eq!(dg.location.line, dp.location.line, "line for {body}");
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for {body}: {dp:?} vs {dg:?}"
    );
    assert_eq!(dg.message, dp.message, "message for {body}");
    assert_eq!(dg.reason, dp.reason, "reason for {body}");
    assert_eq!(dg.help, dp.help, "help for {body}");
    assert_eq!(
        repair_texts(&psrc, &dp),
        repair_texts(&gsrc, &dg),
        "repairs for {body}"
    );
}

#[test]
fn return_value_mismatch_and_operator_position_help_match_plain_checker() {
    for (ret_ty, tail, body) in [
        ("Int", "n", "    return true;"),
        ("Int", "n", "    return b;"),
        ("Int", "n", "    if b { return true; }"),
        ("Int", "n", "    return (true);"),
        ("Int", "n", "    return u();"),
        ("Bool", "b", "    return n + 1;"),
        ("Bool", "b", "    if n > 0 { return n - 2; }"),
        ("Bool", "b", "    return n * 3;"),
        ("Bool", "b", "    return 1;"),
        (
            "Bool",
            "b",
            "    if n > 0 { return 42; } else { return n + 5; }",
        ),
        // Inner subexpression errors still win over outer return mismatch.
        ("Int", "n", "    return missing_var + true;"),
        ("Bool", "b", "    return true + 1;"),
    ] {
        assert_return_parity(ret_ty, tail, body);
    }
}

#[test]
fn unit_return_and_main_return_rules_are_unchanged() {
    let unit_src = "fn probe(n: Int) { if n > 0 { return 1; } }\nfn main() {}\n";
    let d = check_m2(unit_src).expect_err("returning value from unit fn must fail");
    assert_eq!(d.code, codes::E1101);
    assert!(d.message.contains("expected `()`"), "{}", d.message);

    let main_ret = "fn main() { return 1; }\n";
    let dm = check_m2(main_ret).expect_err("main returning value must fail");
    assert_eq!(dm.code, codes::E1101);
}

#[test]
fn symbolic_t_in_return_keeps_copy_bound_rule() {
    let src = "fn f<T: Copy>(t: T) -> Int {\n    if true { return t; }\n    0\n}\nfn main() {}\n";
    let d = check_m2(src).expect_err("returning T from Int template must fail");
    assert_eq!(d.code, codes::E1137, "{d:?}");
}
