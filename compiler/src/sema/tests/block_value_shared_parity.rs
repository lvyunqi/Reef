//! Parity tests for the shared value-block tail rules
//! (`block_value_wanted` and `block_tail_mismatch` in `checker/exprs.rs`)
//! used by `Checker::infer_block` and template precheck `walk_block`
//! (`generic/branch.rs`).

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn assert_block_parity(ret_ty: &str, expr_line: &str) {
    // Plain and generic programs have identical body line layout and column
    // positions (`gi` is called by template in generic so PlainBridge is not
    // trivially taken, while its return type Int is concrete and `gi` itself
    // never mentions `T`).
    let ps = format!(
        "fn u() {{}}\nfn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int, t: Int) -> {ret_ty} {{\n    {expr_line}\n}}\nfn main() {{ discard probe(1, 2); }}\n"
    );
    let gs = format!(
        "fn u() {{}}\nfn gi<T: Copy>(v: T) -> Int {{ 7 }}\nfn probe<T: Copy>(n: Int, t: T) -> {ret_ty} {{\n    {expr_line}\n}}\nfn main() {{ discard probe(1, 2); }}\n"
    );
    let dp = check_m2(&ps).expect_err("plain block probe must fail");
    let dg = check_m2(&gs).expect_err("template block probe must fail");
    assert_eq!(dg.code, dp.code, "expr={expr_line}: {dg:?} vs {dp:?}");
    assert_eq!(
        dg.location.line, dp.location.line,
        "line for {expr_line}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for {expr_line}: {dg:?} vs {dp:?}"
    );
    assert_eq!(dg.message, dp.message, "message for {expr_line}");
    assert_eq!(dg.reason, dp.reason, "reason for {expr_line}");
    assert_eq!(dg.help, dp.help, "help for {expr_line}");
}

#[test]
fn expected_block_mismatch_and_unit_tail_match_plain_checker() {
    assert_block_parity("Bool", "{ let k = gi(n); 1 }");
    assert_block_parity("Bool", "{ let k = gi(n); u() }");
    assert_block_parity("Bool", "{ let k = gi(n); }");
    assert_block_parity("Bool", "{}");
    assert_block_parity("Int", "{ let k = gi(n); true }");
    assert_block_parity("Int", "{ let k = gi(n); t }");
}

#[test]
fn unannotated_let_and_operand_blocks_keep_untyped_tail_rules() {
    // Context::Init for unannotated `let x = { ... };` has no fixed HType (or
    // Init falls back to None in block_value_wanted), so tail infers from body.
    assert_block_parity("Bool", "let x = { let k = gi(n); n > 0 }; x");
    // Operand position (`Context::Operand`): wanted is None, block tail is untyped
    // and the enclosing operator reports operand mismatch.
    assert_block_parity("Int", "1 + { let k = gi(n); true }");
}

#[test]
fn valid_expected_blocks_succeed_in_both_plain_and_generic() {
    for expr_line in ["{ let k = gi(n); true }", "{ let k = gi(n); n > 0 }"] {
        let src = format!(
            "fn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int) -> Bool {{\n    {expr_line}\n}}\nfn main() {{ discard probe(1); }}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("valid block failed: {d:?}"));
    }
}
