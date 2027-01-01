//! Parity tests for the shared `branch_tail_plan` tail-inference context rule
//! used by `Checker::infer_block`, `Checker::match_arm_body`, `Checker::if_branch`
//! and template precheck `PosSpec::with_tail_expected`.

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

fn assert_pair(label: &str, ret: &str, body: &str, expected_code: &str) {
    let arrow = if ret.is_empty() {
        String::new()
    } else {
        format!(" -> {ret}")
    };
    let psrc = format!(
        "fn u() {{}}\nfn r() -> Result<Int, ErrT> {{ Result::Ok(1) }}\nfn probe(n: Int, b: Bool){arrow} {{\n{body}\n}}\nfn main() {{}}\n"
    );
    let gsrc = format!(
        "fn u() {{}}\nfn r() -> Result<Int, ErrT> {{ Result::Ok(1) }}\nfn probe<T: Copy>(n: Int, b: Bool, t: T){arrow} {{\n{body}\n}}\nfn main() {{}}\n"
    );
    let pre = "variant ErrT { Bad }\n";
    let psrc = format!("{pre}{psrc}");
    let gsrc = format!("{pre}{gsrc}");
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
fn untyped_branch_tail_strips_or_keeps_repairs_matching_plain() {
    // Mismatch inside a value-position branch tail with expected `Int`:
    // exercises `Context::Expected` via branch_tail_plan (Some(exp) path).
    for (label, body) in [
        (
            "if tail mismatch",
            "    let x: Int = if b { 1 } else { true };\n    x",
        ),
        (
            "match tail mismatch",
            "    let x: Int = match n {\n        0 => { 1 },\n        _ => { true },\n    };\n    x",
        ),
        ("block tail mismatch", "    let x: Int = { true };\n    x"),
    ] {
        assert_pair(label, "Int", body, codes::E1101);
    }

    // Untyped branch tail (first branch fixes the join type): None(expected) path.
    assert_pair(
        "if untyped second mismatch",
        "Int",
        "    let x = if b { 1 } else { true };\n    x",
        codes::E1114,
    );
    assert_pair(
        "match untyped second mismatch",
        "Int",
        "    let x = match n {\n        0 => { 1 },\n        _ => { true },\n    };\n    x",
        codes::E1129,
    );
}

#[test]
fn value_blocks_and_branches_with_matching_types_accepted() {
    for src in [
        "fn probe(n: Int, b: Bool) -> Int {\n    let x = if b { n } else { n + 1 };\n    let y = match n {\n        0 => { x },\n        _ => { x + 1 },\n    };\n    let z = { y };\n    z\n}\nfn main() { print(probe(1, true)); }\n",
        "fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {\n    let x = if b { n } else { n + 1 };\n    let y = match n {\n        0 => { x },\n        _ => { x + 1 },\n    };\n    let z = { y };\n    z\n}\nfn main() { print(probe(1, true, 0)); }\n",
    ] {
        check_m(src).expect("matching value branch tails must be accepted");
    }
}
