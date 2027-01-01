//! Parity tests for the shared postfix `?` type rule
//! (`propagate_type_rule` in `result_diagnostic.rs`) used by both
//! `Checker::infer_propagate` and template precheck (`check_propagate_htype`
//! in `generic/returns.rs`).

use crate::diag::{Diagnostic, RepairAction, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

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

const PRE: &str = "variant NetErr { Timeout, Refused(Int) }\nvariant AppErr { Denied(Int), Broken }\nfn net(b: Bool) -> Result<Int, NetErr> { if b { Result::Ok(1) } else { Result::Err(NetErr::Timeout) } }\nfn app(b: Bool) -> Result<Int, AppErr> { if b { Result::Ok(2) } else { Result::Err(AppErr::Broken) } }\n";

fn assert_propagate_parity(ret_ty: &str, body: &str) {
    // Body is wrapped in a closure-free template with a concrete non-T operand
    // (or plain equivalent) so `propagate_type_rule` runs in both.
    let plain_fn = if ret_ty.is_empty() {
        format!("fn probe(b: Bool) {{\n{body}\n}}\n")
    } else {
        format!("fn probe(b: Bool) -> {ret_ty} {{\n{body}\n}}\n")
    };
    let plain_main = if ret_ty.starts_with("Result<") {
        format!(
            "fn main() {{\n    match probe(true) {{\n        Result::Ok(v) => {{ discard v; }},\n        Result::Err(e) => {{ discard e; }},\n    }}\n}}\n"
        )
    } else if ret_ty.is_empty() {
        "fn main() { probe(true); }\n".to_string()
    } else {
        format!("fn main() {{ discard probe(true); }}\n")
    };
    let psrc = format!("{PRE}{plain_fn}{plain_main}");

    // Template wrapper: keep the `?` expression in a concrete-return helper template
    // instantiated with `t` (`T: Copy`) so precheck checks `check_propagate_htype`.
    let gret = if ret_ty.is_empty() {
        String::new()
    } else {
        format!(" -> {ret_ty}")
    };
    let gsrc = format!(
        "{PRE}fn probe<T: Copy>(t: T, b: Bool){gret} {{\n    discard t;\n{body}\n}}\n{plain_main}"
    );
    // Avoid `discard t;` before an expression that diverges with `?` triggering
    // unreachable-tail quirks: `discard t;` is fine and keeps `t` Copy.
    let dp = check_m2(&psrc).expect_err("plain ? probe must fail");
    let dg = check_m2(&gsrc).expect_err("template ? probe must fail");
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
        repair_texts(&psrc, &dp),
        repair_texts(&gsrc, &dg),
        "repairs for {body}"
    );
}

#[test]
fn question_non_result_and_enclosing_non_result_and_domain_match_plain() {
    for (ret_ty, body) in [
        (
            "Result<Int, NetErr>",
            "    let x = net(b)?;\n    Result::Ok(x)",
        ),
        // Valid operand, non-Result enclosing function (E1133).
        ("Int", "    let x = net(b)?;\n    x"),
        ("Bool", "    let x = net(b)?;\n    x > 0"),
        ("", "    let x = net(b)?;\n    discard x;"),
        // Non-Result operand (E1132) takes precedence over non-Result return (E1133).
        ("Int", "    let x = 5?;\n    x"),
        (
            "Result<Int, NetErr>",
            "    let x = true?;\n    Result::Ok(x)",
        ),
        (
            "Result<Int, NetErr>",
            "    let x = net(b)?;\n    Result::Ok(x)",
        ),
        // Wrong error domain (E1134).
        (
            "Result<Int, AppErr>",
            "    let x = net(b)?;\n    Result::Ok(x)",
        ),
        (
            "Result<Int, AppErr>",
            "    if b {\n        let y = net(true)?;\n        return Result::Ok(y);\n    }\n    Result::Ok(0)",
        ),
    ] {
        if body == "    let x = net(b)?;\n    Result::Ok(x)" && ret_ty == "Result<Int, NetErr>" {
            continue;
        }
        assert_propagate_parity(ret_ty, body);
    }

    let main_q = format!("{PRE}fn main() {{\n    let x = net(true)?;\n    discard x;\n}}\n");
    let dm = check_m2(&main_q).expect_err("? in main must fail E1133");
    assert_eq!(dm.code, codes::E1133);
}

#[test]
fn symbolic_t_return_label_and_operand_rules_stay_template_specific() {
    // `-> T` with a `?` operand still reports E1133 naming the symbolic `T`
    // label rather than an Int placeholder, after checking E1132 on operand.
    let src_label = format!(
        "{PRE}fn f<T: Copy>(t: T, b: Bool) -> T {{\n    net(b)?\n}}\nfn main() {{ discard f(1, true); }}\n"
    );
    let dl = check_m2(&src_label).expect_err("? in -> T template must fail E1133");
    assert_eq!(dl.code, codes::E1133);
    assert!(dl.message.contains("`T`"), "{}", dl.message);

    // Non-Result operand in a `-> T` template still reports E1132 first.
    let src_nonres = format!(
        "{PRE}fn f<T: Copy>(t: T, b: Bool) -> T {{\n    1?\n}}\nfn main() {{ discard f(1, true); }}\n"
    );
    let dn = check_m2(&src_nonres).expect_err("1? in template must fail E1132");
    assert_eq!(dn.code, codes::E1132);

    // Valid `?` with matching domain and `-> T` return is unaffected on the `let`
    // binding type (success payload Int used as Int, not as T).
    let src_ok = format!(
        "{PRE}fn f<T: Copy>(t: T, b: Bool) -> Result<Int, NetErr> {{\n    let x = net(b)?;\n    Result::Ok(x + 1)\n}}\nfn main() {{\n    match f(1, true) {{\n        Result::Ok(v) => {{ discard v; }},\n        Result::Err(e) => {{ discard e; }},\n    }}\n}}\n"
    );
    check_m2(&src_ok).expect("matching-domain ? inside template must pass");
}

#[test]
fn unbridged_return_question_statements_match_plain_return_rules() {
    // `Stmt::Return` is never bridged in template precheck, and its operand
    // contains `?` so `bridge_return_or_tail` also leaves it on the symbolic
    // walker where `check_propagate_htype` runs.
    for (plain_ret, ret_expr) in [
        ("Result<Int, NetErr>", "net(b)?"),
        ("Int", "net(b)?"),
        ("Bool", "net(b)?"),
        ("Int", "1?"),
        ("Result<Int, AppErr>", "net(b)?"),
        ("Result<Int, NetErr>", "1?"),
    ] {
        let ps = format!("{PRE}fn probe(b: Bool) -> {plain_ret} {{\n    return {ret_expr};\n}}\n")
            + "fn main() {\n    match probe(true) {\n        Result::Ok(v) => { discard v; },\n        Result::Err(e) => { discard e; },\n    }\n}\n";
        // Use non-main-compatible main depending on plain_ret:
        let main_p = if plain_ret.starts_with("Result<") {
            "fn main() {\n    match probe(true) {\n        Result::Ok(v) => { discard v; },\n        Result::Err(e) => { discard e; },\n    }\n}\n"
        } else {
            "fn main() { discard probe(true); }\n"
        };
        let psrc = format!(
            "{PRE}fn probe(b: Bool) -> {plain_ret} {{\n    return {ret_expr};\n}}\n{main_p}"
        );
        let _ = ps;
        // Generic template returning `Option<Int>` with `t` involved so
        // return type never equals operand mismatch unexpectedly; for
        // `plain_ret` concrete `Result<Int, NetErr>` compare against a
        // concrete-return template (Stmt::Return is still unbridged!).
        let gsrc = format!(
            "{PRE}fn probe<T: Copy>(t: T, b: Bool) -> {plain_ret} {{\n    discard t;\n    return {ret_expr};\n}}\n{main_p}"
        );
        let dp = check_m2(&psrc).expect_err("plain return ? must fail");
        let dg = check_m2(&gsrc).expect_err("template return ? must fail");
        assert_eq!(
            dg.code, dp.code,
            "ret={plain_ret} expr={ret_expr}: {dg:?} vs {dp:?}"
        );
        assert_eq!(dg.message, dp.message);
        assert_eq!(dg.reason, dp.reason);
        assert_eq!(dg.help, dp.help);
        assert_eq!(repair_texts(&psrc, &dp), repair_texts(&gsrc, &dg));
    }
}
