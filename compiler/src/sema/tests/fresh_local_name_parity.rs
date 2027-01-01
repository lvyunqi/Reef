//! Differential parity tests for parameter-assignment (`E1106`) suggestions
//! when the template body cannot be delegated wholesale to `PlainBridge`
//! (because the assignment target or right-hand side involves symbolic `T` or
//! calls another generic template), plus unit tests for the shared pure
//! `fresh_local_name_for` candidate search.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashSet;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected E1106 assignment rejection")
}

const PRE: &str = "fn len_of<U: Copy>(u: U) -> Int { 1 }\n";

#[test]
fn shared_fresh_local_name_for_skips_numbered_collisions() {
    let stmts = super::check::checker::stmts::fresh_local_name_for;
    let empty = HashSet::new();
    assert_eq!(stmts(&empty, "t"), "t_mut");
    let one: HashSet<String> = ["t_mut"].into_iter().map(str::to_string).collect();
    assert_eq!(stmts(&one, "t"), "t_mut2");
    let two: HashSet<String> = ["t_mut", "t_mut2"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(stmts(&two, "t"), "t_mut3");
    // A different name's candidate space is independent.
    assert_eq!(stmts(&two, "n"), "n_mut");
}

#[test]
fn nonbridged_parameter_assignment_matches_plain_e1106_help() {
    let cases = [
        ("t: Int", "t: T", "t = { t };\n    0"),
        (
            "t: Int",
            "t: T",
            "let n = 1;\n    t = { let k = n; t };\n    0",
        ),
        ("t: Int, n: Int", "t: T, n: Int", "n = len_of(t);\n    t"),
        (
            "t: Int, n: Int",
            "t: T, n: Int",
            "let t_mut = 1;\n    discard t_mut;\n    n = len_of(t);\n    t",
        ),
        (
            "t: Int, n: Int",
            "t: T, n: Int",
            "{ let t_mut = 1; discard t_mut; }\n    t = { t };\n    0",
        ),
        (
            "t: Int, n: Int",
            "t: T, n: Int",
            "let t_mut2 = 2;\n    discard t_mut2;\n    t = { let z = t; z };\n    0",
        ),
        (
            "t: Int, n: Int",
            "t: T, n: Int",
            "t = { t };\n    let t_mut4 = 0;\n    discard t_mut4;\n    0",
        ),
    ];
    let helper_fn = "fn t_mut(x: Int) -> Int { x }\n";
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (pparams, gparams, body) in cases {
        let psrc = format!(
            "{PRE}{helper_fn}fn probe({pparams}) -> Int {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        let gsrc = format!(
            "{PRE}{helper_fn}fn probe<T: Copy>({gparams}) -> Int {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        total += 1;
        let dp = err_m2(&psrc);
        let dg = err_m2(&gsrc);
        if dp.code != codes::E1106
            || dg.code != dp.code
            || dp.location.line != dg.location.line
            || dp.location.column != dg.location.column
            || dp.message != dg.message
            || dp.reason != dg.reason
            || dp.help != dg.help
        {
            failures.push(format!(
                "body={body:?}:\n  P: {} L{}:{} {} | help={}\n  G: {} L{}:{} {} | help={}",
                dp.code,
                dp.location.line,
                dp.location.column,
                dp.message,
                dp.help,
                dg.code,
                dg.location.line,
                dg.location.column,
                dg.message,
                dg.help
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{}/{} nonbridged E1106 mismatches:\n{}",
        failures.len(),
        total,
        failures.join("\n")
    );
}
