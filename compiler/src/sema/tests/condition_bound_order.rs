//! Differential tests for inner-error precedence in `if`/`while` conditions
//! involving symbolic `T` (`check_cond_bound`) versus `Checker::condition`.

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

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected rejection")
}

const PRELUDE: &str =
    "fn id_ret_b(v: Bool, b: Bool) -> Bool { v }\nfn id_ret_t<U: Copy>(v: U, b: Bool) -> U { v }\n";

#[test]
fn inner_errors_in_symbolic_conditions_precede_e1137_like_plain() {
    let pairs = [
        ("t && missing_name", "t && missing_name"),
        ("missing_left && t", "missing_left && t"),
        ("id_ret_b(t, missing_arg)", "id_ret_t(t, missing_arg)"),
    ];
    for (pc, gc) in pairs {
        for kw in ["if", "while"] {
            let plain_stmt = if kw == "if" {
                format!("if {pc} {{ return b; }} b")
            } else {
                format!("while {pc} {{ break; }} b")
            };
            let gen_stmt = if kw == "if" {
                format!("if {gc} {{ return t; }} t")
            } else {
                format!("while {gc} {{ break; }} t")
            };
            let plain_src = format!(
                "{PRELUDE}\nfn probe(t: Bool, b: Bool) -> Bool {{\n    {plain_stmt}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{PRELUDE}\nfn probe<T: Copy>(t: T, b: Bool) -> T {{\n    {gen_stmt}\n}}\nfn main() {{}}\n"
            );
            let dp = err_m2(&plain_src);
            let dg = err_m2(&gen_src);
            assert_eq!(
                dg.code, dp.code,
                "{kw} `{pc}`/`{gc}`: plain={dp:?} gen={dg:?}"
            );
            assert_eq!(dg.location, dp.location, "{kw} location for `{gc}`");
        }
    }

    let arity_gen = format!(
        "{PRELUDE}fn probe<T: Copy>(t: T) -> T {{\n    if id_ret_t(t, true, missing_extra) {{ t }} else {{ t }}\n}}\nfn main() {{}}\n"
    );
    let dg = err_m2(&arity_gen);
    assert_eq!(dg.code, codes::E1103, "{dg:?}");
}

#[test]
fn clean_symbolic_conditions_still_report_e1137_bound_rule() {
    for kw in ["if", "while"] {
        let cond_body = if kw == "if" {
            "if t { return t; } t"
        } else {
            "while t { break; } t"
        };
        let src = format!("fn probe<T: Copy>(t: T) -> T {{\n    {cond_body}\n}}\nfn main() {{}}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "{kw} bare T condition: {d:?}");
    }

    let d2 = err_m2(
        "fn probe<T: Copy>(t: T) -> T {\n    if t + 1 == 1 { t } else { t }\n}\nfn main() {}\n",
    );
    assert_eq!(d2.code, codes::E1137, "{d2:?}");

    let d3 =
        err_m2("fn probe<T: Copy>(t: T) -> T {\n    if 1 { return t; }\n    t\n}\nfn main() {}\n");
    assert_eq!(d3.code, codes::E1102, "{d3:?}");
}
