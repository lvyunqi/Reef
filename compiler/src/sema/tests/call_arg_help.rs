//! Differential tests for `Checker::check_call` argument-error help wrapping
//! (`call_argument_error`: unit-function `E1008` value hint + enclosing
//! position step) versus template precheck `check_call_bound`.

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

fn repair_texts(d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { text, .. } => format!("replace:{text}"),
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

const PRELUDE: &str = "fn u() {}\nfn one() -> Int { 1 }\nfn flag_fn() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn id_g<U: Copy>(v: U) -> U { v }\n";

fn assert_arg_parity(label: &str, plain_body: &str, gen_body: &str) {
    let plain_src = format!("{PRELUDE}\nfn probe() -> Int {{\n{plain_body}\n}}\nfn main() {{}}\n");
    let gen_src =
        format!("{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{\n{gen_body}\n}}\nfn main() {{}}\n");
    let dp = check_m2(&plain_src).expect_err("plain must fail");
    let dg = check_m2(&gen_src).expect_err("gen must fail");
    assert_eq!(
        dg.code, dp.code,
        "[{label}] code:\nplain={dp:?}\ngen={dg:?}"
    );
    assert_eq!(dg.message, dp.message, "[{label}] message");
    assert_eq!(dg.reason, dp.reason, "[{label}] reason");
    assert_eq!(
        dg.help, dp.help,
        "[{label}] help\nplain: {}\ngen: {}",
        dp.help, dg.help
    );
    assert_eq!(dg.location, dp.location, "[{label}] location");
    assert_eq!(repair_texts(&dp), repair_texts(&dg), "[{label}] repairs");
}

#[test]
fn unit_function_passed_as_arg_has_identical_hint_and_step() {
    assert_arg_parity(
        "unit fn passed to take_int in let init",
        "    let x: Int = take_int(u);\n    x",
        "    let x: Int = take_int(u);\n    1",
    );
    assert_arg_parity(
        "unit fn passed to take_bool",
        "    let x: Bool = take_bool(u);\n    1",
        "    let x: Bool = take_bool(u);\n    1",
    );
    assert_arg_parity(
        "unit fn passed in condition position",
        "    if take_bool(u) {\n        return 1;\n    }\n    0",
        "    if take_bool(u) {\n        return t;\n    }\n    t",
    );
}

#[test]
fn undefined_arg_in_plain_call_inside_template_has_outer_step() {
    assert_arg_parity(
        "missing arg in let init",
        "    let x: Int = take_int(missing_name);\n    x",
        "    let x: Int = take_int(missing_name);\n    t",
    );
    assert_arg_parity(
        "missing arg in condition",
        "    if take_bool(missing_flag) {\n        return 1;\n    }\n    0",
        "    if take_bool(missing_flag) {\n        return t;\n    }\n    t",
    );
}

#[test]
fn symbolic_param_call_arg_does_not_fake_int_sample_or_return_type() {
    let src = "fn id_g<U: Copy>(v: U) -> U { v }\nfn u() {}\nfn probe<T: Copy>(t: T) -> T {\n    let x = id_g(u);\n    t\n}\nfn main() {}\n";
    let dg = check_m2(src).expect_err("u passed to id_g must fail");
    assert_eq!(dg.code, codes::E1008, "{dg:?}");
    assert!(
        !dg.help.contains("such as `0`"),
        "must not fake Int sample 0: {}",
        dg.help
    );
}
