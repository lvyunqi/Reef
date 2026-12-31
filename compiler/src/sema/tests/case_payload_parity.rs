//! Differential and regression tests for `case` constructor payloads
//! (`Color::Green(v)`, `Option::Some(v)`, `Result::Ok(v)` / `Result::Err(e)`)
//! in template precheck when the surrounding expression cannot be delegated
//! to `PlainBridge`.
//!
//! Mirrors `Checker::check_case_payload_shape` and `Checker::expected`:
//! unknown case / `Result` `E1135` context and payload shape (`E1017`) run
//! before the payload expression; the payload is then checked against its
//! declared `HType` in `Context::Expected(pty)` so inner subexpressions,
//! `print` position help (`E1111`), branch type joins (`E1114`/`E1101`) and
//! unit payloads (`E1105`) match the ordinary checker verbatim.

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

const COMMON: &str = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc<T: Copy>(x: T) -> Color { let k = x; Color::Green(1) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g<T: Copy>(v: T, n: Int) -> Int { let k = v; n }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc(x: Int) -> Color { let k = x; Color::Green(1) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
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

fn run_bodies(label: &str, bodies: &[String], ret: &str) -> Vec<String> {
    let mut bad = Vec::new();
    for body in bodies {
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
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
            bad.push(format!(
                "{label} | {body}\n  P: {}\n  G: {}",
                fmt_diag(&plain_src, dp.as_ref()),
                fmt_diag(&gen_src, dg.as_ref())
            ));
        }
    }
    bad
}

#[test]
fn case_payload_unbridged_matrix_matches_plain() {
    let payloads = [
        "gu(1)",
        "(gu(1))",
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "gc(1)",
        "print(gi(1))",
        "(print(gi(1)))",
        "print(gu(1))",
        "u()",
        "if flag { gu(1) } else { u() }",
        "if flag { gb(1) } else { false }",
        "if flag { true } else { gb(1) }",
        "{ let k = gi(1); gu(1) }",
        "{ let k = gi(1); true }",
        "Point(x: gi(1), y: 2)",
        "Point(x: gb(1), y: gi(1))",
        "Point(x: gu(1), y: 1)",
        "Point(x: missing_inner, y: 1)",
        "Option::Some(gu(1))",
        "Option::Some(gi(1))",
        "Option::Some(gb(1))",
        "parse_res(true)",
        "gr(1)",
        "missing_payload",
    ];
    let mut exprs = Vec::new();
    for p in payloads {
        exprs.push(format!("Color::Green({p})"));
        exprs.push(format!("Option::Some({p})"));
        exprs.push(format!("Result::Ok({p})"));
        exprs.push(format!("Result::Err({p})"));
    }
    for h in [
        "Color",
        "Color::Red(1)",
        "Color::Red()",
        "Color::Green",
        "Color::Nope(1)",
        "Missing::Red(1)",
        "Option::Bogus(1)",
        "Option::None(1)",
        "Result::Bogus(1)",
        "Result::Ok",
        "Result::Ok()",
        "if flag { Color::Red } else { Color::Red }",
    ] {
        exprs.push(h.to_string());
    }
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a: Option<Int> = E;",
        "let a: Option<Bool> = E;",
        "let a: Color = E;",
        "print(E);",
        "let a = tint_g(1, E);",
        "return E;",
        "discard E;",
        "{ E }\nprint(1);",
    ];
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in shells {
            bodies.push(sh.replace('E', e));
        }
    }
    let mut bad = run_bodies("case_int_ret", &bodies, "Int");
    bad.extend(run_bodies(
        "case_res_ret",
        &bodies,
        "Result<Int, ParseError>",
    ));
    assert!(
        bad.is_empty(),
        "{} case payload mismatches out of {}:\n{}",
        bad.len(),
        bodies.len() * 2,
        bad.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn result_case_e1135_still_precedes_payload_errors() {
    let source = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    let a = Result::Ok(gu(1));\n    0\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&source).expect_err("Result::Ok in non-Result position must fail E1135");
    assert_eq!(d.code, "E1135");
}
