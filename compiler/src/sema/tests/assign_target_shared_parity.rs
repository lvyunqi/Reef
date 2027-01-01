//! Black-box parity tests for `assign_non_binding_target_error` in
//! `checker/stmts.rs`, shared by `Checker::assign_statement` and template
//! precheck (`check_assign_non_binding_target` in `generic/bindings.rs`).
//! When an assignment target does not resolve to a visible local binding,
//! both checkers choose the same diagnostic: record `E1121`, variant `E1018`,
//! declared function or generic template `E1008`, otherwise `E1001`, always
//! reported at the assignment target token before checking the RHS.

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
    "record Point { x: Int }\n",
    "variant Color { Red, Green }\n",
    "fn helper(v: Int) -> Int { v }\n",
    "fn make_t<T: Copy>(v: T) -> T { v }\n",
);

fn assert_parity_same_pos_and_code(
    label: &str,
    stmt_line: &str,
    plain_after: &str,
    generic_after: &str,
    expected_code: &'static str,
) {
    let plain_src =
        format!("{DECLS}fn probe() {{\n{stmt_line}\n{plain_after}\n}}\nfn main() {{ probe(); }}\n");
    let generic_src = format!(
        "{DECLS}fn probe<T: Copy>(t: T) {{\n{stmt_line}\n{generic_after}\n}}\nfn main() {{ discard make_t(1); probe(true); }}\n"
    );
    let dp = check_m2(&plain_src).expect_err(label);
    let dg = check_m2(&generic_src).expect_err(label);
    assert_eq!(dp.code, expected_code, "{label} plain: {dp:?}");
    assert_eq!(dg.code, expected_code, "{label} generic: {dg:?}");
    assert_eq!(dp.location, dg.location, "{label} location must match");
}

#[test]
fn assign_to_record_and_variant_names_share_e1121_e1018() {
    assert_parity_same_pos_and_code(
        "record assign",
        "    Point = 3;",
        "",
        "    discard t;",
        codes::E1121,
    );
    assert_parity_same_pos_and_code(
        "variant assign",
        "    Color = 3;",
        "",
        "    discard t;",
        codes::E1018,
    );
}

#[test]
fn assign_to_function_and_template_names_share_e1008() {
    assert_parity_same_pos_and_code(
        "plain function assign",
        "    helper = 3;",
        "",
        "    discard t;",
        codes::E1008,
    );
    assert_parity_same_pos_and_code(
        "generic template name assign",
        "    make_t = 3;",
        "",
        "    discard t;",
        codes::E1008,
    );
}

#[test]
fn unknown_assign_target_beats_rhs_errors() {
    assert_parity_same_pos_and_code(
        "unknown target",
        "    ghost = missing_rhs;",
        "",
        "    discard t;",
        codes::E1001,
    );
}

#[test]
fn local_binding_shadowing_function_name_assigns_cleanly() {
    let plain = format!(
        "{DECLS}fn run(v: Int) -> Int {{\n    let mut helper = v;\n    helper = helper + 2;\n    helper\n}}\nfn main() {{ print(run(3)); }}\n"
    );
    check_m2(&plain).expect("plain mutable local sharing function name must assign cleanly");

    let generic = format!(
        "{DECLS}fn run<T: Copy>(t: T, v: Int) -> Int {{\n    discard t;\n    let mut helper = v;\n    helper = helper + 2;\n    helper\n}}\nfn main() {{ print(run(true, 3)); }}\n"
    );
    check_m2(&generic).expect("template mutable local sharing function name must assign cleanly");
}
