//! Parity tests for the shared function-tail type-mismatch rule
//! (`tail_mismatch_rule` in `checker/stmts.rs`) used by both the ordinary
//! `Checker` (`Checker::expected` `Unit` mismatch and
//! `Checker::expected_tail`) and template precheck (`tail_mismatch_help` in
//! `generic/returns.rs`, reached when a tail contains a template call or a
//! `T`-local operand and cannot be delegated to `PlainBridge`).

use crate::diag::{Diagnostic, RepairAction};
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
            RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{text}", &source[*start..*end])
            }
            RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn assert_tail_parity(ret_ty: &str, body: &str, tail: &str) {
    // Both programs use the same function name and same body line layout so
    // line/column/message/help/repair slices line up verbatim.
    let psrc = format!(
        "fn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int, b: Bool) -> {ret_ty} {{\n{body}\n    {tail}\n}}\nfn main() {{ probe(1, true); }}\n"
    );
    let gsrc = format!(
        "fn gi(v: Int) -> Int {{ v }}\nfn probe<T: Copy>(n: Int, b: Bool, t: T) -> {ret_ty} {{\n{body}\n    {tail}\n}}\nfn main() {{ probe(1, true, 0); }}\n"
    );
    let dp = check_m2(&psrc).expect_err("plain tail probe must fail");
    let dg = check_m2(&gsrc).expect_err("template tail probe must fail");
    assert_eq!(
        dg.code, dp.code,
        "body={body} tail={tail}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.line, dp.location.line,
        "line for body={body} tail={tail}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for body={body} tail={tail}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.message, dp.message,
        "message for body={body} tail={tail}"
    );
    assert_eq!(dg.reason, dp.reason, "reason for body={body} tail={tail}");
    assert_eq!(dg.help, dp.help, "help for body={body} tail={tail}");
    assert_eq!(
        repair_texts(&psrc, &dp),
        repair_texts(&gsrc, &dg),
        "repairs for body={body} tail={tail}"
    );
}

#[test]
fn non_unit_tail_operator_and_return_fact_help_match_plain_checker() {
    for (ret_ty, body, tail) in [
        // Template call keeps the tail off PlainBridge (`expr_plain_safe` is
        // false for template callees) while still having concrete type Int.
        ("Bool", "", "gi(1)"),
        ("Bool", "    let k = gi(1);", "k + 1"),
        ("Bool", "", "1 + n"),
        ("Bool", "    if n > 0 { return 1; }", "n + 2"),
        ("Bool", "    if n > 0 { return 1; }", "(n + 2)"),
        (
            "Bool",
            "    if n > 0 { return 1; } else { return 2; }",
            "gi(3)",
        ),
        (
            "Bool",
            "    if n > 0 { return 1; }",
            "true && false || true",
        ),
        ("Int", "", "true"),
        ("Int", "    if n > 0 { return 1; }", "b"),
    ] {
        assert_tail_parity(ret_ty, body, tail);
    }
}

#[test]
fn unit_tail_bare_return_and_plain_mismatch_rules_stay_unchanged() {
    // Non-`T` unit-returning functions run the same `Checker::expected` path.
    let src_no_bare = "fn probe() {\n    1\n}\nfn main() {}\n";
    let d1 = check_m2(src_no_bare).expect_err("value tail in unit fn must fail");
    assert_eq!(d1.code, crate::diag::codes::E1101);

    let src_bare = "fn probe(n: Int) {\n    if n > 0 { return; }\n    1\n}\nfn main() {}\n";
    let d2 = check_m2(src_bare).expect_err("value tail with bare return must fail");
    assert_eq!(d2.code, crate::diag::codes::E1101);
    assert_ne!(d1.help, d2.help, "bare_return help must remain distinct");
}

#[test]
fn let_initializer_and_argument_mismatches_are_not_hijacked_by_tail_help() {
    // Non-tail positions must keep `expected` / `expected_let_init` help rather
    // than switching to `type_mismatch_in_tail`.
    let let_src = "fn gi(v: Int) -> Int { v }\nfn probe(n: Int) -> Bool {\n    let b: Bool = gi(n);\n    b\n}\nfn main() {}\n";
    let d = check_m2(let_src).expect_err("Bool let with Int init must fail");
    assert_eq!(d.code, crate::diag::codes::E1101);
    let control_src = "fn probe(n: Int) -> Bool {\n    let b: Bool = n;\n    b\n}\nfn main() {}\n";
    let control = check_m2(control_src).expect_err("plain let mismatch control");
    assert_eq!(
        d.help, control.help,
        "let init help must keep let-init wording"
    );
}

#[test]
fn non_tail_option_payload_keeps_expected_type_mismatch_not_tail_help() {
    // Inside an `Option::Some` payload, `Checker::expected` checks the payload;
    // a binary `Int + Int` where `Bool` is expected must keep `type_mismatch`
    // help and never `type_mismatch_in_tail` (operator/return-fact help).
    let plain = "fn gi(v: Int) -> Int { v }\nfn main() {\n    let o: Option<Bool> = Option::Some(gi(1) + 1);\n    discard o;\n}\n";
    let generic = "fn gi(v: Int) -> Int { v }\nfn f<T: Copy>(t: T) -> Option<Bool> {\n    Option::Some(gi(1) + 1)\n}\nfn main() {\n    discard f(0);\n}\n";
    let dp = check_m2(plain).expect_err("plain payload mismatch");
    let dg = check_m2(generic).expect_err("generic payload mismatch");
    assert_eq!(dp.code, crate::diag::codes::E1101);
    assert_eq!(dg.code, dp.code, "{dg:?} vs {dp:?}");
    assert_eq!(dg.message, dp.message, "{dg:?} vs {dp:?}");
}
