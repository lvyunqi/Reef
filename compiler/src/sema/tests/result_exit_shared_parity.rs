//! Parity tests for the shared `Result` consumption-mode rule
//! (`check_result_exit` in `check.rs`) now reused by template precheck
//! (`generic/branch.rs::check_value_exit` and
//! `generic/results.rs::check_result_exit_bound`) instead of duplicate
//! `ResultUse` -> `E1130`/`E1131` matches.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = "variant NetErr { Timeout, Refused(Int) }\nfn net(b: Bool) -> Result<Int, NetErr> { if b { Result::Ok(1) } else { Result::Err(NetErr::Timeout) } }\n";

fn check_pair(
    ret_ty: &str,
    body: &str,
    tail: &str,
) -> (Result<(), Diagnostic>, Result<(), Diagnostic>) {
    let sig_p = if ret_ty.is_empty() {
        "fn probe(b: Bool)".to_string()
    } else {
        format!("fn probe(b: Bool) -> {ret_ty}")
    };
    let pmain = |call: &str| -> String {
        if ret_ty.starts_with("Result<") {
            format!(
                "fn main() {{\n    match {call} {{\n        Result::Ok(v) => {{ discard v; }},\n        Result::Err(e) => {{ discard e; }},\n    }}\n}}\n"
            )
        } else if ret_ty.is_empty() {
            format!("fn main() {{ {call}; }}\n")
        } else {
            format!("fn main() {{ discard {call}; }}\n")
        }
    };
    let psrc = format!(
        "{PRE}{sig_p} {{\n{body}\n    {tail}\n}}\n{}",
        pmain("probe(true)")
    );

    let sig_g = if ret_ty.is_empty() {
        "fn probe<T: Copy>(t: T, b: Bool)".to_string()
    } else {
        format!("fn probe<T: Copy>(t: T, b: Bool) -> {ret_ty}")
    };
    let gsrc = format!(
        "{PRE}{sig_g} {{\n{body}\n    {tail}\n}}\n{}",
        pmain("probe(0, true)")
    );
    (check_m2(&psrc), check_m2(&gsrc))
}

#[test]
fn result_exit_store_discard_and_forward_modes_match_plain_checker() {
    for (ret_ty, body, tail, expect_ok) in [
        // Store mode: Result value bound by `let` -> E1130.
        ("", "    let x = net(b);\n    discard x;", "", false),
        // Discard mode: Result tail of unit-returning block -> E1131.
        ("", "", "net(b)", false),
        // Branch tail with Discard rmode inside a discarded block.
        ("", "    { net(b) }", "", false),
        ("", "    if b { net(b) } else { net(false) }", "", false),
        // Forward mode in a `Result` tail: allowed.
        ("Result<Int, NetErr>", "", "net(b)", true),
        (
            "Result<Int, NetErr>",
            "",
            "if b { net(b) } else { net(false) }",
            true,
        ),
        ("Result<Int, NetErr>", "", "{ net(b) }", true),
        // Store mode inside `print` argument: handled by print check -> E1131.
        ("", "    print(net(b));", "", false),
    ] {
        let (dp, dg) = check_pair(ret_ty, body, tail);
        match (dp, dg) {
            (Ok(()), Ok(())) => assert!(expect_ok, "expected rejection for {body} | {tail}"),
            (Err(a), Err(b)) => {
                assert!(!expect_ok, "unexpected rejection {a:?} for {body} | {tail}");
                assert_eq!(b.code, a.code, "code for {body} | {tail}");
                assert_eq!(b.message, a.message, "message for {body} | {tail}");
                assert_eq!(b.reason, a.reason, "reason for {body} | {tail}");
                assert_eq!(b.help, a.help, "help for {body} | {tail}");
            }
            (p, g) => panic!("verdict mismatch for {body} | {tail}: plain={p:?} generic={g:?}"),
        }
    }
}
