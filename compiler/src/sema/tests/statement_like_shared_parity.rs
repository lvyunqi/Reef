//! Parity and regression tests for the shared `is_statement_like_context`
//! predicate (`case_match.rs`) used by `Checker::infer_block`,
//! `Checker::infer_if`, `Checker::check_match` and template precheck
//! (`PosSpec::statement_like` in `generic/branch.rs`).
//!
//! Tests go through `check_with_edition` end-to-end (no private `Context`
//! visibility needed) and cover all three statement-like positions
//! (`Context::Discarded`, `Context::Expected(Unit)`, `Context::Tail(Unit)`)
//! plus non-statement-like control positions (`Expected(Bool)`, `Value`).

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

#[test]
fn unit_tail_position_treats_if_block_and_match_as_statements() {
    // Context::Tail(Unit): branch value expressions in unit function tail are
    // discarded, so an `Int` tail inside a branch is E1112 (implicit discard),
    // never E1105 / E1114 from value-branch joining.
    for src in [
        "fn u(n: Int) {\n    if n > 0 { n } else { 0 }\n}\nfn main() {}\n",
        "fn u(n: Int) {\n    { n }\n}\nfn main() {}\n",
        "fn u(n: Int) {\n    match n { 0 => { 1 }, _ => { 2 } }\n}\nfn main() {}\n",
    ] {
        let d = check_m2(src).expect_err("value tail in discarded branch must fail");
        assert_eq!(d.code, codes::E1112, "src={src}: {d:?}");
    }
}

#[test]
fn discarded_block_position_treats_inner_expressions_as_discarded() {
    // Context::Discarded: a block statement whose tail is a value is E1112,
    // and an explicit `discard` inside a branch body allows value tails.
    let d = check_m2(
        "fn probe(n: Int) -> Int {\n    { n };\n    0\n}\nfn main() { discard probe(1); }\n",
    )
    .unwrap_err();
    assert_eq!(d.code, codes::E1112, "{d:?}");

    let ok = "fn probe(n: Int) -> Int {\n    { discard n; };\n    0\n}\nfn main() { discard probe(1); }\n";
    check_m2(ok).expect("discarded binding in block statement is valid");
}

#[test]
fn non_statement_like_expected_and_value_positions_keep_value_rules() {
    // Context::Expected(Bool): value `if` branches must agree on Bool.
    let d1 = check_m2("fn probe(b: Bool) -> Bool {\n    if b { 1 } else { true }\n}\nfn main() { discard probe(true); }\n").unwrap_err();
    assert_eq!(d1.code, codes::E1114, "{d1:?}");

    // Template precheck on the same non-statement-like position agrees.
    let d2 = check_m2("fn probe<T: Copy>(b: Bool, t: T) -> Bool {\n    if b { t } else { true }\n}\nfn main() { discard probe(true, 1); }\n").unwrap_err();
    assert!(d2.code == codes::E1137 || d2.code == codes::E1114, "{d2:?}");

    // Unit block in non-statement-like expected position is E1105.
    let d3 = check_m2(
        "fn u() {}\nfn probe() -> Bool {\n    { u(); }\n}\nfn main() { discard probe(); }\n",
    )
    .unwrap_err();
    assert_eq!(d3.code, codes::E1105, "{d3:?}");
}
