//! Differential tests for `match` expressions and `return`/`tail` positions
//! in template precheck when the surrounding expression cannot be delegated
//! to `PlainBridge` (for example the scrutinee or an arm body calls a generic
//! template or mixes symbolic `T` and concrete branches).
//!
//! Locks parity with `Checker::check_match`, `Checker::return_value` and
//! `Checker::expected_tail`: notably `return expr;` in a unit-returning
//! template checks `expr` in `Context::Return(())` (a value position, not a
//! statement-like position), so a value-producing branch of type `Int` or
//! `Bool` reports `E1101` (`type_mismatch_in_unit_return`) at the operand
//! start just like the ordinary checker.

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
variant ParseError { InvalidDigit, OutOfRange }
variant Wrap { W(Int), U, B(Bool) }
fn u() {}
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn opt_int(b: Bool) -> Option<Int> {
    if b { Option::Some(1) } else { Option::None }
}
fn opt_bool(b: Bool) -> Option<Bool> {
    if b { Option::Some(true) } else { Option::None }
}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn wrap_v(b: Bool) -> Wrap {
    if b { Wrap::W(1) } else { Wrap::U }
}
fn color_v(b: Bool) -> Color {
    if b { Color::Red } else { Color::Green(2) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gw<T: Copy>(x: T) -> Wrap { let k = x; Wrap::W(1) }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gw(x: Int) -> Wrap { let k = x; Wrap::W(1) }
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

fn check_pairs(label: &str, pairs: &[(String, String)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (p, g) in pairs {
        let dp = check_m2(p).err();
        let dg = check_m2(g).err();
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
                    && repair_texts(p, x) == repair_texts(g, y)
            }
            _ => false,
        };
        if !matched {
            let p_body = p
                .lines()
                .filter(|l| !l.starts_with("fn ") || l.contains("probe"))
                .skip_while(|l| l.starts_with("fn ") && !l.contains("probe"))
                .collect::<Vec<_>>()
                .join(" | ");
            bad.push(format!(
                "{label} | {p_body}\n  P: {}\n  G: {}",
                fmt_diag(p, dp.as_ref()),
                fmt_diag(g, dg.as_ref())
            ));
        }
    }
    bad
}

fn mk_pair(sig_plain: &str, sig_gen: &str, body: &str) -> (String, String) {
    (
        format!("{COMMON}{PLAIN_DECLS}{sig_plain} {{\n{body}\n}}\nfn main() {{}}\n"),
        format!("{COMMON}{GEN_DECLS}{sig_gen} {{\n{body}\n}}\nfn main() {{}}\n"),
    )
}

fn summarize(label: &str, bad: Vec<String>) -> String {
    if bad.is_empty() {
        return String::new();
    }
    format!(
        "\n### {label} ({} mismatches):\n{}",
        bad.len(),
        bad.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
    )
}

#[test]
fn match_unbridged_matrix_matches_plain() {
    let scrutinees = [
        "go(1)",
        "opt_int(true)",
        "gr(1)",
        "parse_res(true)",
        "gw(1)",
        "wrap_v(true)",
        "color_v(true)",
        "gp(1)",
        "gu(1)",
        "gi(1)",
        "gb(1)",
        "Option::Some(gi(1))",
        "Option::Some(gr(1))",
        "Option::None",
        "(go(1))",
        "if flag { go(1) } else { opt_int(false) }",
        "if flag { gi(1) } else { 2 }",
    ];
    let arms_sets = [
        "{ Option::None => { 1 }, Option::Some(v) => { v } }",
        "{ Option::None => { gi(1) }, Option::Some(v) => { v + 1 } }",
        "{ Option::None => { gb(1) }, Option::Some(v) => { v } }",
        "{ Option::None => { 1 }, Option::Some(_) => { 2 } }",
        "{ Option::None => { 1 } }",
        "{ Option::Some(v) => { v } }",
        "{ Result::Ok(v) => { v }, Result::Err(_) => { 0 } }",
        "{ Result::Ok(v) => { v + 1 }, Result::Err(e) => { 0 } }",
        "{ Result::Ok(v) => { gb(1) }, Result::Err(e) => { gi(1) } }",
        "{ Result::Ok(v) => { v }, Result::Err(e) => { v } }",
        "{ Wrap::W(v) => { v + gi(1) }, Wrap::U => { gi(1) }, Wrap::B(b) => { gi(1) } }",
        "{ Wrap::W(v) => { v }, Wrap::U => { gb(1) }, Wrap::B(b) => { gi(1) } }",
        "{ Wrap::W(v) => { gu(1) }, Wrap::U => { u() }, Wrap::B(b) => { print(1) } }",
        "{ Color::Red => { 1 }, Color::Green(v) => { v } }",
        "{ true => { gi(1) }, false => { 2 } }",
        "{ true => { gi(1) }, false => { gb(1) } }",
        "{ 0 => { gi(1) }, _ => { 2 } }",
        "{ 0 => { gi(1) }, _ => { gb(1) } }",
        "{ _ => { gu(1) } }",
        "{ _ => { return gi(1); } }",
        "{ _ => { let v = gi(1); v } }",
        "{ 0 => { let k = gi(1); missing_in_arm }, _ => { 2 } }",
        "{ 0 => { let x = gi(1); let x = 2; x }, _ => { 1 } }",
    ];
    let mut inner_bodies = Vec::new();
    for s in scrutinees {
        for a in arms_sets {
            inner_bodies.push(format!("match {s} {a}"));
        }
    }
    let mut pairs = Vec::new();
    for ib in &inner_bodies {
        for sh in [
            "let a = __VAL__;",
            "return __VAL__;",
            "print(__VAL__);",
            "let a = take_int(__VAL__);",
            "__VAL__",
        ] {
            let mut body = sh.replace("__VAL__", ib);
            if !body.ends_with(';')
                && !body.starts_with('{')
                && !body.starts_with("if ")
                && !body.starts_with("match ")
            {
                // keep bare tail as tail
            }
            pairs.push(mk_pair(
                "fn probe(flag: Bool) -> Int",
                "fn probe<T: Copy>(t: T, flag: Bool) -> Int",
                &body,
            ));
            // Also in a Result-returning function to exercise Forward rmode and E1135/E1130 exits:
            pairs.push(mk_pair(
                "fn probe(flag: Bool) -> Result<Int, ParseError>",
                "fn probe<T: Copy>(t: T, flag: Bool) -> Result<Int, ParseError>",
                &body,
            ));
        }
    }
    let bad = check_pairs("match", &pairs);
    assert!(bad.is_empty(), "{}", summarize("match", bad));
}

#[test]
fn return_tail_unbridged_matrix_matches_plain() {
    let exprs = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gp(1)",
        "gr(1)",
        "print(gi(1))",
        "(print(gi(1)))",
        "if flag { gi(1) } else { gb(1) }",
        "if flag { gb(1) } else { gi(1) }",
        "if flag { gi(1) } else { 2 }",
        "if flag { true } else { gb(1) }",
        "if flag { gu(1) } else { u() }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); gu(1) }",
        "{ return gb(1); }",
        "{ return gu(1); }",
        "{ return gi(1); }",
        "gi(1) + 1",
        "gb(1) + 1",
        "gb(1) == true",
        "gi(1) == true",
        "gb(1) && false",
        "!gb(1)",
        "-gb(1)",
        "gr(1)?",
        "gi(1)?",
    ];
    let mut pairs = Vec::new();
    for (ret_sig, ret, tail_fallback) in [
        (" -> Int", "0", "0"),
        (" -> Bool", "false", "false"),
        (" -> Point", "Point(x: 1, y: 2)", "Point(x: 1, y: 2)"),
        ("", "", "print(1);"),
        (
            " -> Result<Int, ParseError>",
            "parse_res(true)",
            "parse_res(true)",
        ),
    ] {
        let _ = ret;
        for e in exprs {
            for is_ret in [true, false] {
                let body = if is_ret {
                    format!("return {e};\n{tail_fallback}")
                } else {
                    e.to_string()
                };
                pairs.push(mk_pair(
                    &format!("fn probe(flag: Bool){ret_sig}"),
                    &format!("fn probe<T: Copy>(t: T, flag: Bool){ret_sig}"),
                    &body,
                ));
                pairs.push(mk_pair(
                    &format!("fn probe(flag: Bool){ret_sig}"),
                    &format!("fn probe<T: Copy>(t: T, flag: Bool){ret_sig}"),
                    &(if is_ret {
                        format!("return ({e});\n{tail_fallback}")
                    } else {
                        format!("({e})")
                    }),
                ));
            }
        }
    }
    let bad = check_pairs("ret_tail", &pairs);
    assert!(bad.is_empty(), "{}", summarize("ret_tail", bad));
}
