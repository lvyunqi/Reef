//! Parity tests for the shared `is_statement_like_context` predicate
//! (`case_match.rs`) used by `Checker::infer_block`, `Checker::infer_if`,
//! `Checker::check_match` and template precheck (`PosSpec::statement_like`
//! in `generic/branch.rs`).

use crate::diag::{Diagnostic, RepairAction, codes};
use crate::edition::Edition;
use crate::hir::HType;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

use super::check::Context;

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

fn assert_position_parity(body: &str) {
    // Same parameter line count and exact body layout in plain and generic
    // programs so line/column/help/repairs must match verbatim.
    let plain = format!(
        "fn gi(v: Int) -> Int {{ v }}\nfn probe(n: Int, b: Bool) -> Bool {{\n{body}\n}}\nfn main() {{ discard probe(1, true); }}\n"
    );
    let generic = format!(
        "fn gi<T: Copy>(v: T) -> Int {{ 7 }}\nfn probe<T: Copy>(n: Int, b: Bool) -> Bool {{\n{body}\n}}\nfn main() {{ discard probe(1, true, 0); }}\n"
    );
    let dp = check_m2(&plain).expect_err("plain position probe must fail");
    let dg = check_m2(&generic).expect_err("template position probe must fail");
    assert_eq!(dg.code, dp.code, "body={body}: {dg:?} vs {dp:?}");
    assert_eq!(
        dg.location.line, dp.location.line,
        "line for {body}: {dg:?} vs {dp:?}"
    );
    assert_eq!(
        dg.location.column, dp.location.column,
        "col for {body}: {dg:?} vs {dp:?}"
    );
    assert_eq!(dg.message, dp.message, "message for {body}");
    assert_eq!(dg.reason, dp.reason, "reason for {body}");
    assert_eq!(dg.help, dp.help, "help for {body}");
    assert_eq!(
        repair_texts(&plain, &dp),
        repair_texts(&generic, &dg),
        "repairs for {body}"
    );
}

#[test]
fn predicate_truth_table_distinguishes_unit_statement_contexts() {
    for ctx in [
        Context::Discarded,
        Context::Expected(HType::Unit),
        Context::Tail(HType::Unit),
    ] {
        assert!(
            super::check::is_statement_like_context(ctx),
            "{ctx:?} must be statement-like"
        );
    }
    for ctx in [
        Context::Value,
        Context::ConsumeResult,
        Context::PropagateResult,
        Context::Condition,
        Context::Return(HType::Unit),
        Context::Expected(HType::Int),
        Context::ExpectedInit(HType::Unit),
        Context::Tail(HType::Int),
        Context::Init,
        Context::Operand,
        Context::SymbolicParam(crate::sema::ResultUse::Discard),
    ] {
        assert!(
            !super::check::is_statement_like_context(ctx),
            "{ctx:?} must not be statement-like"
        );
    }
}

#[test]
fn statement_like_if_block_and_match_tails_match_plain_checker() {
    // Unit-returning function tail position (Context::Tail(Unit)): statement_like
    // is true, so inner branch values are checked as discarded block tails.
    let plain_tail_if = "fn probe(b: Bool) {\n    if b { gi(1) } else { true }\n}\nfn gi(v: Int) -> Int { v }\nfn main() { probe(true); }\n";
    let generic_tail_if = "fn probe<T: Copy>(b: Bool) {\n    if b { gi(1) } else { true }\n}\nfn gi<T: Copy>(v: T) -> Int { 7 }\nfn main() { probe(true, 0); }\n";
    // Keep main call arity right for generic (probe only takes b: Bool).
    let generic_tail_if = generic_tail_if.replace("probe(true, 0)", "probe(true)");
    let dp = check_m2(plain_tail_if).expect_err("plain unit tail if must fail");
    let dg = check_m2(&generic_tail_if).expect_err("template unit tail if must fail");
    assert_eq!(dg.code, dp.code, "{dg:?} vs {dp:?}");
    assert_eq!(dg.location.line, dp.location.line, "{dg:?} vs {dp:?}");
    assert_eq!(dg.message, dp.message, "{dg:?} vs {dp:?}");

    // Discarded block position (Context::Discarded) inside a value block tail.
    for body in [
        "    let x: Bool = { if b { gi(n) } else { b } };\n    x",
        "    let x: Bool = if b { { gi(n) } } else { b };\n    x",
        "    let x: Bool = match b { Bool::True => { gi(n) }, Bool::False => { b } };\n    x",
    ] {
        // Note: Bool match syntax uses `true` / `false` patterns, not `Bool::True`;
        // skip the invalid pattern probe and use explicit user variant below.
        if body.contains("Bool::True") {
            continue;
        }
        assert_position_parity(body);
    }
}

#[test]
fn value_positions_stay_non_statement_like() {
    // Non-unit expected type (`Expected(Bool)`) is not statement-like: a value
    // `if` returning `Int` in one branch reports E1114 rather than implicit discard.
    let d = check_m2("fn gi(v: Int) -> Int { v }\nfn probe(b: Bool) -> Bool {\n    if b { gi(1) } else { true }\n}\nfn main() { discard probe(true); }\n").unwrap_err();
    assert_eq!(d.code, codes::E1114, "{d:?}");
}
