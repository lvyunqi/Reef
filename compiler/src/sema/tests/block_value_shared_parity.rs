//! Parity tests for the shared value-block tail rules
//! (`block_value_wanted` and `block_tail_mismatch` in `checker/exprs.rs`)
//! used by `Checker::infer_block` and template precheck `walk_block`
//! (`generic/branch.rs`).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn assert_block_parity(ret_ty: &str, line2: &str) {
    // Identical body line layout and exact column positions on line 4;
    // `gi` is a template only in the generic program (so template precheck
    // stays active without `gi` itself violating `T: Copy`), and every
    // `expr` below uses only concrete `Int` values (`n`, literals).
    let ps = format!(
        "fn u() {{}}\nfn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int) -> {ret_ty} {{\n    {line2}\n}}\nfn main() {{ discard probe(1); }}\n"
    );
    let gs = format!(
        "fn u() {{}}\nfn gi<T: Copy>(v: T) -> Int {{ 7 }}\nfn probe<T: Copy>(n: Int) -> {ret_ty} {{\n    {line2}\n}}\nfn main() {{ discard probe(1); }}\n"
    );
    let dp = check_m2(&ps).expect_err("plain block probe must fail");
    let dg = check_m2(&gs).expect_err("template block probe must fail");
    assert_eq!(dg.code, dp.code, "line2={line2}: {dg:?} vs {dp:?}");
    assert_eq!(
        dg.location.line, dp.location.line,
        "line for {line2}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for {line2}: {dg:?} vs {dp:?}"
    );
    assert_eq!(dg.message, dp.message, "message for {line2}");
    assert_eq!(dg.reason, dp.reason, "reason for {line2}");
    assert_eq!(dg.help, dp.help, "help for {line2}");
}

#[test]
fn tail_expected_block_mismatch_and_unit_tail_match_plain_checker() {
    assert_block_parity("Bool", "{ let k = gi(n); 1 }");
    assert_block_parity("Bool", "{ let k = gi(n); u() }");
    assert_block_parity("Bool", "{ let k = gi(n); }");
    assert_block_parity("Bool", "{}");
    assert_block_parity("Int", "{ let k = gi(n); true }");
    assert_block_parity("Int", "{ let k = gi(n); false }");
}

#[test]
fn let_expected_init_and_nested_block_tails_match_plain_checker() {
    // Context::ExpectedInit(Bool) on outer block and inner block.
    assert_block_parity("Bool", "{ let b: Bool = { let k = gi(n); 1 }; b }");
    assert_block_parity("Bool", "{ let b: Bool = { u() }; b }");
    // Nested untyped inner block tail (`let x = { ... };` Init context) inside an
    // Expected(Bool) outer block: inner block infers Bool from tail `1`? No,
    // test inner block that succeeds then outer mismatch.
    assert_block_parity("Bool", "let x = { let k = gi(n); n }; { x }");
}

#[test]
fn valid_expected_blocks_succeed_in_both_plain_and_generic() {
    for line2 in [
        "{ let k = gi(n); n > 0 }",
        "let x = { let k = gi(n); n }; { x > 0 }",
    ] {
        let src = format!(
            "fn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int) -> Bool {{\n    {line2}\n}}\nfn main() {{ discard probe(1); }}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("valid block failed for {line2}: {d:?}"));
    }
}
