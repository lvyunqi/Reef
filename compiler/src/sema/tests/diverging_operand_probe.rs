//! Temporary probe for diverging branch operand fallback types in non-bridged
//! template precheck.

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

const COMMON: &str = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit }
fn u() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g<T: Copy>(v: T, n: Int) -> Int { let k = v; n }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g(v: Int, n: Int) -> Int { let k = v; n }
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

#[test]
fn probe_diverging_branch_operands() {
    let divs = [
        "{ let k = gi(1); return 1; }",
        "{ let k = gi(1); return parse_res(true); }",
        "{ let k = gi(1); loop { return gi(1); } }",
        "if flag { return 1; } else { let k = gi(1); return 2; }",
        "if flag { let k = gi(1); return 1; } else { return 2; }",
        "match gi(1) { 0 => { let k = gi(1); return 1; }, _ => return 2 }",
        "match gi(1) { 0 => return 1, _ => { let k = gi(1); return 2; } }",
    ];
    let mut exprs = Vec::new();
    for d in divs {
        exprs.push(format!("{d}?"));
        exprs.push(format!("-{d}"));
        exprs.push(format!("!{d}"));
        exprs.push(format!("{d} + 1"));
        exprs.push(format!("{d} == true"));
        exprs.push(format!("{d} && true"));
        exprs.push(format!("{d}.x"));
        exprs.push(format!("({d})"));
        exprs.push(d.to_string());
    }
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a: Bool = E;",
        "let a: Point = E;",
        "let a: Result<Int, ParseError> = E;",
        "return E;",
        "print(E);",
        "discard E;",
        "if E { return 1; }",
        "while E { break; }",
        "let a = tint_g(1, E);",
        "match E { 0 => 1, _ => 2 }",
        "match E { true => 1, false => 2 }",
        "{ E }\nprint(1);",
        "if flag { E } else { print(1); }\nprint(1);",
        "E",
    ];
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in shells {
            bodies.push(sh.replace('E', e));
        }
    }
    let mut buckets: Vec<(String, Vec<String>)> = Vec::new();
    let mut total = 0usize;
    for ret in ["Int", "Bool", "Result<Int, ParseError>"] {
        for body in &bodies {
            total += 1;
            let tail = if body.ends_with('}') || body.ends_with('?') || body.contains("E") {
                String::new()
            } else {
                String::new()
            };
            let _ = tail;
            let body_src = if body.starts_with("match")
                || body.starts_with('{')
                || body.starts_with("if flag { E }")
                || !body.ends_with(';')
            {
                format!("{body}\n0")
            } else {
                body.clone()
            };
            let body_src = if ret == "Bool" && body == "E" {
                "false".to_string()
            } else if ret == "Result<Int, ParseError>" && body == "E" {
                "parse_res(true)".to_string()
            } else if !body.ends_with(';') {
                format!(
                    "{body}\n{}",
                    if ret == "Bool" {
                        "false"
                    } else if ret.starts_with("Result") {
                        "parse_res(true)"
                    } else {
                        "0"
                    }
                )
            } else {
                format!(
                    "{body}\n{}",
                    if ret == "Bool" {
                        "return false;"
                    } else if ret.starts_with("Result") {
                        "return parse_res(true);"
                    } else {
                        "return 0;"
                    }
                )
            };
            let _ = body_src;
            let body_final = if body.ends_with(';') {
                format!(
                    "{body}\n{}",
                    if ret == "Bool" {
                        "return false;"
                    } else if ret.starts_with("Result") {
                        "return parse_res(true);"
                    } else {
                        "return 0;"
                    }
                )
            } else {
                format!(
                    "{body}\n{}",
                    if ret == "Bool" {
                        "false"
                    } else if ret.starts_with("Result") {
                        "parse_res(true)"
                    } else {
                        "0"
                    }
                )
            };
            let plain_src = format!(
                "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int) -> {ret} {{\n{body_final}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> {ret} {{\n{body_final}\n}}\nfn main() {{}}\n"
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
                    "{} vs {} ({ret})",
                    dp.as_ref().map_or("OK", |d| d.code),
                    dg.as_ref().map_or("OK", |d| d.code)
                );
                let entry = format!(
                    "{body_final}\n  P: {}\n  G: {}",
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
    let mut out = String::new();
    let mut sum = 0usize;
    for (key, items) in &buckets {
        sum += items.len();
        out.push_str(&format!("BUCKET {key} count={}\n", items.len()));
        for it in items.iter().take(2) {
            out.push_str(it);
            out.push('\n');
        }
    }
    assert!(sum == 0, "{sum} mismatches out of {total}:\n{out}");
}
