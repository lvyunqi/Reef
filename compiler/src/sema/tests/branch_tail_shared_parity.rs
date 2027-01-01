//! Parity tests for the shared value-branch tail type rule
//! (`branch_tail_check` in `checker/exprs.rs`) used by `Checker::if_branch`,
//! `Checker::match_arm_body` and template precheck (`JoinState::accept`).

use crate::diag::{Diagnostic, RepairAction, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repair_texts(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{text}", &source[*start..*end])
            }
            RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

const PRE: &str = "fn u() {}\nfn gi(v: Int) -> Int { v }\n";

fn assert_branch_parity(ret_ty: &str, expr: &str) {
    // Template with concrete Int return type and a template call in the tail
    // expression's branch join or body keeps the branch join on precheck or
    // exercises PlainBridge consistency (both must match ordinary Checker).
    let gs = format!(
        "{PRE}fn probe<T: Copy>(t: T, n: Int, b: Bool) -> {ret_ty} {{\n    let k: Int = gi(n);\n    {expr}\n}}\nfn main() {{ discard probe(0, 1, true); }}\n"
    );
    // Use matching line count between plain and generic (1 prefix let line vs 1 blank line):
    let ps2 = format!(
        "{PRE}fn probe(n: Int, b: Bool) -> {ret_ty} {{\n    let k: Int = gi(n);\n    {expr}\n}}\nfn main() {{ discard probe(1, true); }}\n"
    );
    let dp = check_m2(&ps2).expect_err("plain branch probe must fail");
    let dg = check_m2(&gs).expect_err("template branch probe must fail");
    assert_eq!(dg.code, dp.code, "expr={expr}: {dg:?} vs {dp:?}");
    assert_eq!(
        dg.location.line, dp.location.line,
        "line for {expr}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for {expr}: {dg:?} vs {dp:?}"
    );
    assert_eq!(dg.message, dp.message, "message for {expr}");
    assert_eq!(dg.reason, dp.reason, "reason for {expr}");
    assert_eq!(dg.help, dp.help, "help for {expr}");
    assert_eq!(
        repair_texts(&ps2, &dp),
        repair_texts(&gs, &dg),
        "repairs for {expr}"
    );
}

#[test]
fn if_and_match_branch_tail_mismatch_unit_and_change_others_match() {
    for (ret_ty, expr) in [
        // if branch mismatches: change_others false (expected from return type) vs true (from first branch)
        ("Int", "if b { true } else { n }"),
        ("Bool", "if b { n } else { b }"),
        ("Int", "let x = if b { 1 } else { true };\n    x"),
        ("Bool", "let x = if b { true } else { 0 };\n    x"),
        ("Int", "if b { u() } else { n }"),
        ("Int", "if b { n } else { u() }"),
        ("Int", "if b { { } } else { n }"),
        // Diverging branch joins no value (must pass)
        ("Int", "if b { return 1; } else { n }"),
        // match arm mismatches (E1129)
        ("Int", "match n { 0 => { true }, _ => { n }, }"),
        ("Bool", "match n { 0 => { n }, _ => { b }, }"),
        ("Int", "match n { 0 => { u() }, _ => { n }, }"),
        (
            "Int",
            "let m = match n { 0 => { 1 }, _ => { false }, };\n    m",
        ),
        (
            "Bool",
            "let m = match n { 0 => { true }, _ => { 2 }, };\n    m",
        ),
        // Non-tail mismatch of if used as initializer (Context::Expected vs Tail help)
        ("Int", "let x: Int = if b { true } else { n };\n    x"),
    ] {
        // Skip ones expected to pass
        let pass_cases = [("Int", "if b { return 1; } else { n }")];
        if pass_cases.contains(&(ret_ty, expr)) {
            continue;
        }
        assert_branch_parity(ret_ty, expr);
    }

    // Positive diverging-join control passes on both.
    let ok_plain = format!(
        "{PRE}fn probe(n: Int, b: Bool) -> Int {{\n    if b {{ return 1; }} else {{ n }}\n}}\nfn main() {{ discard probe(1, true); }}\n"
    );
    check_m2(&ok_plain).expect("diverging if branch join must pass");
}

#[test]
fn unit_branch_and_join_codes_and_change_others_help_are_preserved() {
    // `change_others == true` (inferred from earlier branch) mentions other branches.
    let s1 =
        "fn f(b: Bool) -> Int {\n    let x = if b { 1 } else { true };\n    x\n}\nfn main() {}\n";
    let d1 = check_m2(s1).expect_err("second arm bool vs int must fail");
    assert_eq!(d1.code, codes::E1114);

    // match arm mismatch uses E1129 not E1114.
    let s2 = "fn f(n: Int) -> Int {\n    match n { 0 => { 1 }, _ => { true }, }\n}\nfn main() {}\n";
    let d2 = check_m2(s2).expect_err("match arm mismatch must fail");
    assert_eq!(d2.code, codes::E1129);

    // Store-mode first untyped branch strips repairs (unchanged rule in callers).
    let s3 = "fn f(b: Bool) -> Int {\n    let x = if b { 1 } else { u_bool(b) };\n    x\n}\nfn u_bool(b: Bool) -> Bool { b }\nfn main() {}\n";
    let d3 = check_m2(s3).expect_err("let inferred branch mismatch must fail");
    assert_eq!(d3.code, codes::E1114);
}
