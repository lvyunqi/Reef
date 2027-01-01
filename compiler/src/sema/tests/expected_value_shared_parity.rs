//! Parity tests for the shared expected-value mismatch rule
//! (`expected_value_mismatch` in `checker/stmts.rs`) used by `Checker::expected`,
//! `Checker::expected_let_init` and template case payload precheck
//! (`check_case_payload_value` in `generic/expr.rs`).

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

fn assert_case_payload_parity(payload_ty: &str, expr: &str) {
    // `gi` returns Int in both programs (generic over T in the generic
    // program, concrete in the plain program) and returns literal `7` so it
    // never mentions T or violates `T: Copy`, while calling a template keeps
    // the caller on the template precheck path. Probe and main line layouts
    // are byte-identical so line/column/help/repairs must match.
    let plain_gi = "fn gi(v: Int) -> Int { v }";
    let generic_gi = "fn gi<T: Copy>(v: T) -> Int { 7 }";
    let body = format!(
        "\nfn u() {{}}\nvariant Wrap {{ V({payload_ty}) }}\nfn probe(n: Int, b: Bool) -> Int {{\n    let w = Wrap::V({expr});\n    discard w;\n    n\n}}\nfn main() {{ discard probe(1, true); }}\n"
    );
    let ps = format!("{plain_gi}{body}");
    let gs = format!("{generic_gi}{body}");
    let dp = check_m2(&ps).expect_err("plain payload probe must fail");
    let dg = check_m2(&gs).expect_err("template payload probe must fail");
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
        repair_texts(&ps, &dp),
        repair_texts(&gs, &dg),
        "repairs for {expr}"
    );
}

#[test]
fn case_payload_mismatch_codes_and_help_match_plain_checker() {
    assert_case_payload_parity("Bool", "gi(n)");
    assert_case_payload_parity("Bool", "gi(n) + 1");
    assert_case_payload_parity("Int", "b");
    assert_case_payload_parity("Bool", "u()");
    assert_case_payload_parity("Bool", "(u())");
    assert_case_payload_parity("Int", "u()");
}

#[test]
fn unit_value_and_unit_expected_positions_keep_e1105_rules() {
    // Unit in a non-unit expected position is E1105, even in main.
    let d =
        check_m2("fn u() {}\nfn main() {\n    let x: Int = u();\n    discard x;\n}\n").unwrap_err();
    assert_eq!(d.code, codes::E1105, "{d:?}");

    // Template expecting `T` rejects `u()` with E1105 at precheck too.
    let g = check_m2(
        "fn u() {}\nfn f<T: Copy>(t: T) -> T {\n    u()\n}\nfn main() { discard f(1); }\n",
    )
    .unwrap_err();
    assert_eq!(g.code, codes::E1105, "{g:?}");
}

#[test]
fn expected_and_let_init_positions_keep_their_specific_mismatch_help() {
    // expected_let_init with a later use forcing Int keeps let-use help (E1101).
    let let_src = "fn gi<T: Copy>(v: T) -> Int { 7 }\nfn probe(n: Int) -> Int {\n    let mut x: Bool = gi(n);\n    x = 2;\n    discard x;\n    0\n}\nfn main() { discard probe(1); }\n";
    let dl = check_m2(let_src).unwrap_err();
    assert_eq!(dl.code, codes::E1101, "{dl:?}");

    // Plain expected mismatch on a non-let, non-branch expression.
    let exp_src = "fn gi<T: Copy>(v: T) -> Int { 7 }\nfn probe(n: Int) -> Bool {\n    gi(n)\n}\nfn main() { discard probe(1); }\n";
    let de = check_m2(exp_src).unwrap_err();
    assert_eq!(de.code, codes::E1101, "{de:?}");
}
