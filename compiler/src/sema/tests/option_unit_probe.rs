//! Temporary differential probe for PR #634.

use crate::diag::Diagnostic;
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
            crate::diag::RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{}", &source[*start..*end], text)
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

const COMMON: &str = r#"record Flags { flag: Bool, n: Int }
variant ParseError { InvalidDigit, OutOfRange }
variant MySum { MInt(Int), MBool(Bool), MUnit }
fn u() {}
fn u2() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn foo_opt_i(x: Option<Int>) -> Int { 1 }
fn foo_opt_b(x: Option<Bool>) -> Bool { true }
fn foo_i(x: Int) -> Int { x }
fn foo_b(x: Bool) -> Bool { x }
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gopt<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
"#;
const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gopt(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
"#;

fn fmt_diag(src: &str, d: Option<&Diagnostic>) -> String {
    match d {
        None => "OK".to_string(),
        Some(d) => format!(
            "{} L{}:{} | {} | reason: {} | help: {} | repairs: {:?}",
            d.code,
            d.location.line,
            d.location.column,
            d.message,
            d.reason,
            d.help,
            repair_texts(src, d)
        ),
    }
}

type Buckets = Vec<(String, Vec<String>)>;

fn record_case(buckets: &mut Buckets, body: &str, ret: &str, plain_src: &str, gen_src: &str) {
    let dp = check_m2(plain_src).err();
    let dg = check_m2(gen_src).err();
    let matched = match (&dp, &dg) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.code == y.code
                && x.message == y.message
                && x.reason == y.reason
                && x.help == y.help
                && x.sibling_operand == y.sibling_operand
                && x.location.line == y.location.line
                && x.location.column == y.location.column
                && repair_texts(plain_src, x) == repair_texts(gen_src, y)
        }
        _ => false,
    };
    if !matched {
        let key = format!(
            "{} vs {}",
            dp.as_ref().map_or("OK", |d| d.code),
            dg.as_ref().map_or("OK", |d| d.code)
        );
        let entry = format!(
            "[ret={ret}] {body}\n  P: {}\n  G: {}",
            fmt_diag(plain_src, dp.as_ref()),
            fmt_diag(gen_src, dg.as_ref())
        );
        if let Some((_, v)) = buckets.iter_mut().find(|(k, _)| k == &key) {
            if v.len() < 4 {
                v.push(entry);
            } else {
                v.push(String::new());
            }
        } else {
            buckets.push((key, vec![entry]));
        }
    }
}

fn report(label: &str, b: Buckets) -> String {
    if b.is_empty() {
        return format!("\n=== {label}: ALL MATCH ===\n");
    }
    let mut out = format!("\n=== {label} ===\n");
    for (k, items) in b {
        let count = items.len();
        out.push_str(&format!("BUCKET {k} count>={count}\n"));
        let mut shown = 0;
        for it in items {
            if it.is_empty() {
                continue;
            }
            out.push_str(it);
            out.push('\n');
            shown += 1;
            if shown >= 4 {
                break;
            }
        }
    }
    out
}

fn run_stmt_cases(label: &str, inits: &[&str], shells: &[&str], rets: &[&str]) -> String {
    let mut buckets: Buckets = Vec::new();
    for ret in rets {
        let end = match *ret {
            "" => "print(0);".to_string(),
            "Bool" => "return false;".to_string(),
            r if r.starts_with("Result<Bool") => "return parse_res(true);".to_string(),
            "Int" => "return 0;".to_string(),
            _ => "return Result::Ok(0);".to_string(),
        };
        for init in inits {
            for sh in shells {
                let b = sh.replace('E', init);
                let body = if b.ends_with(';') {
                    format!("{b}\n{end}")
                } else {
                    b
                };
                let retsig = if ret.is_empty() {
                    String::new()
                } else {
                    format!(" -> {ret}")
                };
                let plain_src = format!(
                    "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool){{retsig}} {{\nlet mut m = 0;\nlet mut fl: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
                );
                let gen_src = format!(
                    "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool){retsig} {{\nlet mut m = 0;\nlet mut fl: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
                );
                record_case(&mut buckets, &body, ret, &plain_src, &gen_src);
            }
        }
    }
    report(label, buckets)
}

#[test]
fn probe_s1_let_infer_diverging() {
    let inits = [
        "{ let k = gi(1); return 5; }",
        "{ let k = gi(1); return true; }",
        "if flag { let k = gi(1); return 5; } else { return 6; }",
        "if flag { return gi(1); } else { let k = gi(1); return 7; }",
        "{ let k = gi(1); return gi(2); }",
        "{ let k = gi(1); }",
        "gu(1)",
    ];
    let uses = ["let a = E;", "let a: Int = E;", "let a: Bool = E;"];
    // Test chained uses of the bound name a.
    let mut all = String::new();
    let tails = [
        "let q: Bool = a;",
        "let q: Int = a;",
        "if a { print(1); }",
        "a + 1",
        "a && true",
        "print(a);",
        "let z = a == 1;",
        "let z = a == true;",
        "m = a;",
        "fl = a;",
        "foo_i(a)",
        "foo_b(a)",
    ];
    let mut buckets: Buckets = Vec::new();
    for ret in ["Int", "Bool", ""] {
        let end = if ret.is_empty() {
            "print(0);".to_string()
        } else {
            format!(
                "return {}; {}",
                if ret == "Int" { "0" } else { "false" },
                "print(1);"
            )
        };
        for init in inits {
            for sh in uses {
                for ut in tails {
                    let b1 = sh.replace('E', init);
                    let stmt2 = if matches!(*ut, "a + 1" | "a && true" | "foo_i(a)" | "foo_b(a)") {
                        format!("let w = {ut};")
                    } else if *ut == "if a { print(1); }" {
                        ut.to_string()
                    } else if ut.ends_with(';') {
                        ut.to_string()
                    } else {
                        format!("let w = {ut};")
                    };
                    let tail_line = if ret.is_empty() {
                        "print(0);".to_string()
                    } else {
                        format!("return {};", if ret == "Int" { "0" } else { "false" })
                    };
                    let body = format!("{b1}\n{stmt2}\n{tail_line}");
                    let _ = end;
                    let retsig = if ret.is_empty() {
                        String::new()
                    } else {
                        format!(" -> {ret}")
                    };
                    let plain_src = format!(
                        "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool){retsig} {{\n{body}\n}}\nfn main() {{}}\n"
                    );
                    let gen_src = format!(
                        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool){retsig} {{\n{body}\n}}\nfn main() {{}}\n"
                    );
                    record_case(&mut buckets, &body, ret, &plain_src, &gen_src);
                }
            }
        }
    }
    all.push_str(&report("s1_let_infer_diverging", buckets));
    assert!(
        all.is_empty(),
        "{}",
        all.chars().take(30000).collect::<String>()
    );
}

#[test]
fn probe_s2_option_cases() {
    let vals = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "u()",
        "(gu(1))",
        "Option::None",
        "Option::None(1)",
        "Option::None(gu(1))",
        "Option::Some(missing_xyz)",
        "Option::None(missing_xyz)",
        "print(1)",
        "if flag { gu(1) } else { 1 }",
        "if flag { gi(1) } else { true }",
        "{ let k = gi(1); u() }",
    ];
    let mut exprs = Vec::new();
    for v in vals {
        exprs.push(format!("Option::Some({v})"));
        exprs.push(format!("Option::None({v})"));
        exprs.push(format!("Option::Some(({v}))"));
    }
    exprs.push("Option::Some".to_string());
    exprs.push("Option::None".to_string());
    exprs.push("Option::Some()".to_string());
    exprs.push("Option::None()".to_string());
    let expr_refs: Vec<&str> = exprs.iter().map(String::as_str).collect();
    let shells = [
        "let a = E;",
        "let a: Option<Int> = E;",
        "let a: Option<Bool> = E;",
        "return E;",
        "let a = foo_opt_i(E);",
        "let a = foo_opt_b(E);",
        "print(E);",
        "discard E;",
        "{ E }",
        "let a = match E { Option::None => 1, Option::Some(v) => gi(1) };",
    ];
    let out = run_stmt_cases(
        "s2_option_cases",
        &expr_refs,
        &shells,
        &["Int", "Bool", "Option<Int>"],
    );
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(30000).collect::<String>()
    );
}

#[test]
fn probe_s3_result_cases() {
    let vals = [
        "Result::Ok(gi(1))",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Ok(gb(1))",
        "Result::Ok(gu(1))",
        "Result::Bad(1)",
        "Result::Ok",
        "Result::Ok()",
    ];
    let shells = [
        "let a = E;",
        "let a: Result<Int, ParseError> = E;",
        "return E;",
        "let a = E?;",
        "print(E);",
        "discard E;",
        "return if flag { E } else { parse_res(false) };",
        "{ E }",
        "let a = { let k = gi(1); E };",
        "let a = if flag { let k = gi(1); E } else { parse_res(true) };",
    ];
    let out = run_stmt_cases(
        "s3_result_cases",
        &vals,
        &shells,
        &["Int", "Bool", "Result<Int, ParseError>", ""],
    );
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(30000).collect::<String>()
    );
}

#[test]
fn probe_s4_diverging_return_tail() {
    let vals = [
        "{ let k = gi(1); return 5; }",
        "{ let k = gi(1); return true; }",
        "if flag { let k = gi(1); return 5; } else { return 6; }",
        "match gopt(1) { Option::None => { let k = gi(1); return 1; }, Option::Some(v) => { let q = gi(1); return v; } }",
        "({ let k = gi(1); return 5; })",
        "gu(1)",
        "(gu(1))",
    ];
    let shells = ["return E;", "{ return E; }"];
    let mut all = run_stmt_cases("s4_diverging_return", &vals, &shells, &["Int", "Bool", ""]);
    // Function tail directly E (no trailing statements).
    let mut buckets: Buckets = Vec::new();
    for ret in ["Int", "Bool", ""] {
        let retsig = if ret.is_empty() {
            String::new()
        } else {
            format!(" -> {ret}")
        };
        for v in &vals {
            let body = format!("let a = gi(1);\n{v}");
            let plain_src = format!(
                "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool){retsig} {{\n{body}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool){retsig} {{\n{body}\n}}\nfn main() {{}}\n"
            );
            record_case(&mut buckets, &body, ret, &plain_src, &gen_src);
        }
    }
    all.push_str(&report("s4_diverging_tail", buckets));
    assert!(
        out_empty(&all),
        "{}",
        all.chars().take(30000).collect::<String>()
    );
}

fn out_empty(s: &str) -> bool {
    !s.contains("BUCKET")
}

#[test]
fn probe_s5_expected_fit_operator_and_payload() {
    let vals = [
        "gi(1) + true",
        "gb(1) && 1",
        "gi(1) == true",
        "gb(1) + 1",
        "(gi(1) + true)",
        "gu(1) + 1",
        "gu(1)",
        "if flag { gi(1) } else { true }",
        "{ let k = gi(1); true }",
        "MySum::MInt(1)",
    ];
    let shells = [
        "let a = MBool(E);",
        "let a = MInt(E);",
        "let a = Flags(n: E, flag: true);",
        "let a = Flags(flag: E, n: 1);",
        "let a = foo_i(E);",
        "let a = foo_b(E);",
        "let a: Int = E;",
        "let a: Bool = E;",
    ];
    let out = run_stmt_cases("s5_expected_fit", &vals, &shells, &["Int"]);
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(30000).collect::<String>()
    );
}

#[test]
fn probe_s6_conditions_unbridged() {
    let conds = [
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); }",
        "if flag { gi(1) } else { true }",
        "if flag { gi(1) } else { gb(1) }",
        "match gopt(1) { Option::None => 1, Option::Some(v) => v }",
        "match gopt(1) { Option::None => true, Option::Some(v) => v > 0 }",
        "print(gi(1))",
        "!gi(1)",
        "!gb(1)",
    ];
    let mut shells = Vec::new();
    for c in conds {
        shells.push(format!("if {c} {{ print(1); }}"));
        shells.push(format!("while {c} {{ break; }}"));
    }
    let srefs: Vec<&str> = shells.iter().map(String::as_str).collect();
    let out = run_stmt_cases("s6_conditions", &["0"], &srefs, &["Int"]);
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(30000).collect::<String>()
    );
}

#[test]
fn probe_s7_discard_forms() {
    let vals = [
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); u() }",
        "{ let k = gi(1); }",
        "if flag { gi(1) } else { gu(1) }",
        "if flag { gu(1) } else { u() }",
        "(gu(1))",
        "(print(1))",
        "((gu(1)))",
        "if flag { gu(1) } else { print(1) }",
    ];
    let shells = [
        "discard E;",
        "discard (E);",
        "{ discard E; }",
        "{ E }",
        "let a = { E };",
        "if flag { E }",
        "if flag { let k = gi(1); E }",
    ];
    let out = run_stmt_cases("s7_discard", &vals, &shells, &["Int", ""]);
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(30000).collect::<String>()
    );
}
