//! Black-box parity tests for `check_print_value_type` in `checker/exprs.rs`,
//! shared verbatim by `Checker::print_arguments` and template precheck
//! (`check_concrete_print_arg_htype` in `generic/concrete.rs`): after string
//! literal and `Result`-discard checks, `Unit` values report `E1105`, non-`Result`
//! records/variants report `E1108`, and `Int`/`Bool` values are accepted.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const DECLS: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "variant Color { Red, Green(Int) }\n",
    "variant E { Bad }\n",
    "fn unit_fn() { }\n",
    "fn make_r(v: Int) -> Result<Int, E> { Result::Ok(v) }\n",
);

fn run_pair(
    plain_stmt: &str,
    generic_stmt: &str,
) -> (Result<(), Diagnostic>, Result<(), Diagnostic>) {
    let plain =
        format!("{DECLS}fn probe(v: Int) {{\n{plain_stmt}\n}}\nfn main() {{ probe(1); }}\n");
    let generic = format!(
        "{DECLS}fn probe<T: Copy>(v: Int, t: T) {{\n    discard t;\n{generic_stmt}\n}}\nfn main() {{ probe(1, true); }}\n"
    );
    (check_m2(&plain), check_m2(&generic))
}

fn assert_both_ok(label: &str, stmt: &str) {
    let (p, g) = run_pair(stmt, stmt);
    assert!(p.is_ok(), "{label} plain: {p:?}");
    assert!(g.is_ok(), "{label} generic: {g:?}");
}

fn assert_both_code(label: &str, stmt: &str, code: &'static str) {
    let (p, g) = run_pair(stmt, stmt);
    let dp = p.expect_err(&format!("{label} plain must fail"));
    let dg = g.expect_err(&format!("{label} generic must fail"));
    assert_eq!(dp.code, code, "{label} plain: {dp:?}");
    assert_eq!(dg.code, code, "{label} generic: {dg:?}");
}

#[test]
fn scalar_and_string_print_arguments_still_pass() {
    assert_both_ok("int", "    print(42);");
    assert_both_ok("bool", "    print(true);");
    assert_both_ok("str", "    print(\"hello\");");
    assert_both_ok("paren str m2", "    print((\"grouped\"));");
    assert_both_ok("expr int", "    print(v + 3);");
}

#[test]
fn unit_print_argument_reports_e1105_in_both() {
    assert_both_code("direct unit call", "    print(unit_fn());", codes::E1105);
    assert_both_code(
        "parenthesised unit call",
        "    print((unit_fn()));",
        codes::E1105,
    );
}

#[test]
fn aggregate_print_argument_reports_e1108_in_both() {
    assert_both_code(
        "record print",
        "    print(Point(x: 1, y: 2));",
        codes::E1108,
    );
    assert_both_code("unit variant print", "    print(Color::Red);", codes::E1108);
    assert_both_code(
        "payload variant print",
        "    print(Color::Green(3));",
        codes::E1108,
    );
}

#[test]
fn result_print_argument_still_reports_e1131_before_print_type_check() {
    assert_both_code("Result print", "    print(make_r(1));", codes::E1131);
}
