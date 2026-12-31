//! Differential regression tests for typed record field values (including
//! `Bool` fields), mutable assignment right-hand sides, discard forms and
//! nested `Result` exit positions on non-`PlainBridge` template paths.
//!
//! Locks verbatim parity with `Checker` for field-value `Context::Expected`,
//! assignment `Context::Expected`, unit/discard diagnostics, postfix `?`
//! consumption (`E1132`/`E1133`/`E1134`) and `Result` exit modes across
//! parentheses, blocks and branch tails.

use crate::diag::Diagnostic;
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
record Nest { inner: Flags, ok: Bool }
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn parse_bool_res(b: Bool) -> Result<Bool, ParseError> {
    if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gf<T: Copy>(x: T) -> Flags { let k = x; Flags(flag: true, n: 1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gbr<T: Copy>(x: T) -> Result<Bool, ParseError> { let k = x; parse_bool_res(true) }
fn gr_opt<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gf(x: Int) -> Flags { let k = x; Flags(flag: true, n: 1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gbr(x: Int) -> Result<Bool, ParseError> { let k = x; parse_bool_res(true) }
fn gr_opt(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
"#;

fn fmt_diag(src: &str, d: Option<&Diagnostic>) -> String {
    match d {
        None => "OK".to_string(),
        Some(d) => format!(
            "{} L{}:{} | {}\n     reason: {}\n     help: {}\n     repairs: {:?}",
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

fn run_set(label: &str, exprs: &[String], shells: &[&str], rets: &[&str]) -> Buckets {
    let mut buckets: Vec<(String, Vec<String>)> = Vec::new();
    for ret in rets {
        let end = match *ret {
            "Bool" => "return false;",
            r if r.starts_with("Result") => "return parse_res(true);",
            _ => "return 0;",
        };
        for e in exprs {
            for sh in shells {
                let b = sh.replace('E', e);
                let body = if b.ends_with(';') {
                    format!("{b}\n{end}")
                } else {
                    b
                };
                let plain_src = format!(
                    "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool) -> {ret} {{\nlet mut m = 0;\nlet mut fl: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
                );
                let gen_src = format!(
                    "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool) -> {ret} {{\nlet mut m = 0;\nlet mut fl: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
                );
                let dp = check_m2(&plain_src).err();
                let dg = check_m2(&gen_src).err();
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
                            && repair_texts(&plain_src, x) == repair_texts(&gen_src, y)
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
                        "{body}\n  P: {}\n  G: {}",
                        fmt_diag(&plain_src, dp.as_ref()),
                        fmt_diag(&gen_src, dg.as_ref())
                    );
                    if let Some((_, v)) = buckets.iter_mut().find(|(k, _)| k == &key) {
                        v.push(entry);
                    } else {
                        buckets.push((key, vec![entry]));
                    }
                }
            }
        }
    }
    let _ = label;
    buckets
}

fn report(label: &str, b: Buckets) -> String {
    if b.is_empty() {
        return String::new();
    }
    let mut out = format!("\n=== {label} ===\n");
    for (k, items) in b {
        out.push_str(&format!("BUCKET {k} count={}\n", items.len()));
        for it in items.iter().take(4) {
            out.push_str(it);
            out.push('\n');
        }
    }
    out
}

#[test]
fn field_bool_and_assign_rhs_unbridged_match_plain() {
    let vals = [
        "gu(1)",
        "(gu(1))",
        "gb(1)",
        "gi(1)",
        "gf(1)",
        "gr(1)",
        "print(1)",
        "(print(1))",
        "if flag { gu(1) } else { u() }",
        "if flag { gi(1) } else { 2 }",
        "if flag { gb(1) } else { true }",
        "{ let k = gi(1); u() }",
        "{ let k = gi(1); }",
        "{ let k = gi(1); gi(1) }",
        "{ return gi(1); }",
        "match gr_opt(1) { Option::None => { gi(1) }, Option::Some(v) => { v } }",
        "match gr_opt(1) { Option::None => { true }, Option::Some(v) => { v == 1 } }",
    ];
    let mut exprs = Vec::new();
    for v in vals {
        exprs.push(format!("Flags(flag: {v}, n: 1)"));
        exprs.push(format!("Flags(flag: 1, n: {v})"));
        exprs.push(format!("Flags(flag: {v}, n: 1)"));
    }
    let shells = [
        "let a = E;",
        "let a: Flags = E;",
        "fl = E;",
        "m = E;",
        "let a = Nest(inner: E, ok: true);",
    ];
    // Also assignment expressions directly as E in fl/m:
    let mut assign_exprs = Vec::new();
    for v in vals {
        assign_exprs.push(v.to_string());
        assign_exprs.push(format!("({v})"));
        assign_exprs.push(format!("if flag {{ {v} }} else {{ u() }}"));
    }
    let b1 = run_set("field", &exprs, &shells, &["Int"]);
    let b2 = run_set("assign", &assign_exprs, &["fl = E;", "m = E;"], &["Int"]);
    let out = report("field_bool", b1) + &report("assign_rhs", b2);
    assert!(out.is_empty(), "{out}");
}

#[test]
fn result_exit_and_propagate_nested_unbridged_match_plain() {
    let inners = [
        "gr(1)",
        "(gr(1))",
        "((gr(1)))",
        "parse_res(true)",
        "gbr(1)",
        "if flag { gr(1) } else { parse_res(false) }",
        "{ let k = gi(1); gr(1) }",
        "{ let k = gi(1); if flag { gr(1) } else { parse_res(false) } }",
    ];
    let mut exprs = Vec::new();
    for i in inners {
        exprs.push(format!("{i}?"));
        exprs.push(format!("({i})?"));
        exprs.push(format!("({i}?)"));
        exprs.push(format!("!{i}"));
        exprs.push(format!("{i} == 1"));
        exprs.push(format!("{i} + 1"));
        exprs.push(i.to_string());
    }
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "return E;",
        "print(E);",
        "discard E;",
        "{ E }\nprint(1);",
        "if flag { E }\nprint(1);",
        "E",
    ];
    let b = run_set(
        "res_exit",
        &exprs,
        &shells,
        &[
            "Int",
            "Bool",
            "Result<Int, ParseError>",
            "Result<Bool, ParseError>",
        ],
    );
    let out = report("res_exit", b);
    assert!(
        out.is_empty(),
        "{}",
        out.chars().take(24000).collect::<String>()
    );
}
