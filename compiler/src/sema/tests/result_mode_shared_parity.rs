//! Regression and parity tests for `result_mode_for_context` reuse in
//! `Checker::expected_tail` and `Checker::return_value` (`checker.rs`):
//! both positions forward `Result` values (`ResultUse::Forward`) only when
//! the declared return / tail type is `Result<T, E>`, and use
//! `ResultUse::Discard` otherwise. `Result` values are consumed immediately
//! with `match` or `?` in callers (never stored in `let` bindings).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = "variant E { Bad }\nfn make(v: Int) -> Result<Int, E> { Result::Ok(v) }\n";
const CONSUME: &str =
    "match run(1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }";

#[test]
fn result_return_and_tail_positions_forward_result_values() {
    // Explicit `return make(...);` in a `Result` function forwards.
    let src_ret = format!(
        "{PRE}fn run(v: Int) -> Result<Int, E> {{\n    return make(v);\n}}\nfn main() {{\n    {CONSUME}\n}}\n"
    );
    check_m2(&src_ret).expect("Result return operand must forward Result");

    // Bare function tail `make(v)` in a `Result` function forwards.
    let src_tail = format!(
        "{PRE}fn run(v: Int) -> Result<Int, E> {{\n    make(v)\n}}\nfn main() {{\n    {CONSUME}\n}}\n"
    );
    check_m2(&src_tail).expect("Result tail operand must forward Result");

    // Template returning Result<Int, E> using `?` and `Result::Ok` tail.
    let src_gen = format!(
        "{PRE}fn run<T: Copy>(v: T, code: Int) -> Result<Int, E> {{\n    discard v;\n    let x = make(code)?;\n    Result::Ok(x)\n}}\nfn main() {{\n    match run(true, 3) {{ Result::Ok(v) => {{ print(v); }}, Result::Err(e) => {{ print(0); }} }}\n}}\n"
    );
    check_m2(&src_gen).expect("template Result tail and ? must forward/consume Result");

    // Template forwarding a bare `Result` tail call (`make(v)` is non-T and Result).
    let src_gen_tail = format!(
        "{PRE}fn run<T: Copy>(v: T, code: Int) -> Result<Int, E> {{\n    discard v;\n    make(code)\n}}\nfn main() {{\n    match run(true, 3) {{ Result::Ok(v) => {{ print(v); }}, Result::Err(e) => {{ print(0); }} }}\n}}\n"
    );
    check_m2(&src_gen_tail).expect("template bare Result tail must forward Result");
}

#[test]
fn non_result_return_and_tail_positions_keep_discard_rmode() {
    // Non-Result return type (Int): a Result-producing tail operand is E1131
    // (Result discarded in a non-Result function), never E1130.
    let src_disc = format!("{PRE}fn bad(v: Int) -> Int {{\n    make(v)\n}}\nfn main() {{}}\n");
    let d1 = check_m2(&src_disc).expect_err("Result tail in Int function must fail");
    assert_eq!(d1.code, crate::diag::codes::E1131, "{d1:?}");

    // Explicit `return make(v);` in a non-Result Int function also discards (`E1131`),
    // matching the template precheck for the same non-T Result operand.
    let plain = format!("{PRE}fn bad(v: Int) -> Int {{\n    return make(v);\n}}\nfn main() {{}}\n");
    let generic = format!(
        "{PRE}fn bad<T: Copy>(v: Int, t: T) -> Int {{\n    discard t;\n    return make(v);\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&plain).expect_err("plain return Result in Int fn must fail");
    let dg = check_m2(&generic).expect_err("generic return Result in Int fn must fail");
    assert_eq!(dp.code, dg.code, "{dp:?} vs {dg:?}");
}
