//! Differential matrix for non-`T` parameter positions and concrete-return
//! template calls that cannot be delegated wholesale to `PlainBridge`.
//!
//! Every call site fixes `T` from concrete argument positions, while the
//! expression under test sits in a concrete non-`T` parameter slot (`Int`,
//! `Bool`, `Point`, `Option<Int>`) or the call result is used at an outer
//! position. Both sides therefore expect the exact same `Context` and
//! `ResultUse` at the tested site, so code, message, reason, help, location
//! and repair texts must match verbatim.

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
record Wrap { inner: Point, ok: Bool }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn one() -> Int { 1 }
fn flag_fn() -> Bool { true }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_pt(p: Point) -> Int { p.x }
fn take_pair(a: Int, b: Bool) -> Int { a }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn mix_g<T: Copy>(v: T, n: Int, b: Bool) -> Int {
    let k = v;
    let m = n;
    let z = b;
    m
}
fn gp_g<T: Copy>(v: T, p: Point, o: Option<Int>) -> Int {
    let k = v;
    let m = p.x;
    let z = o;
    m
}
fn rfn_g<T: Copy>(v: T, n: Int) -> Result<Int, ParseError> {
    let k = v;
    let m = n;
    parse_res(true)
}
fn bfn_g<T: Copy>(v: T, n: Int) -> Bool {
    let k = v;
    let m = n;
    true
}
fn ptn_g<T: Copy>(v: T, n: Int) -> Point {
    let k = v;
    let m = n;
    Point(x: m, y: 1)
}
"#;

const PLAIN_DECLS: &str = r#"fn mix_g(v: Int, n: Int, b: Bool) -> Int {
    let k = v;
    let m = n;
    let z = b;
    m
}
fn gp_g(v: Int, p: Point, o: Option<Int>) -> Int {
    let k = v;
    let m = p.x;
    let z = o;
    m
}
fn rfn_g(v: Int, n: Int) -> Result<Int, ParseError> {
    let k = v;
    let m = n;
    parse_res(true)
}
fn bfn_g(v: Int, n: Int) -> Bool {
    let k = v;
    let m = n;
    true
}
fn ptn_g(v: Int, n: Int) -> Point {
    let k = v;
    let m = n;
    Point(x: m, y: 1)
}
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

fn check_cases(label: &str, cases: &[String]) -> Vec<String> {
    let mut bad = Vec::new();
    for raw_body in cases {
        let body = complete_int_body(raw_body);
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(t: Int, flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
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

fn complete_int_body(raw: &str) -> String {
    let t = raw.trim();
    let block_like = (t.ends_with('}')
        && !t.starts_with("let ")
        && !t.starts_with("return ")
        && !t.starts_with("discard "))
        || t.starts_with("loop ")
        || t.starts_with("while ");
    if t.ends_with(';') || block_like {
        format!("{raw}\nreturn 0;")
    } else {
        raw.to_string()
    }
}

#[test]
fn probe_non_t_param_positions_in_mixed_templates() {
    let exprs = [
        "missing_name",
        "missing1 + missing2",
        "missing2 + 1",
        "true",
        "false && missing_b",
        "u()",
        "(u())",
        "print(1)",
        "print(missing_in_print)",
        "parse_res(true)",
        "(parse_res(true))",
        "parse_res(true)?",
        "1?",
        "Option::None",
        "Option::None()",
        "Option::None(1)",
        "Option::Some",
        "Option::Some()",
        "Option::Some(1)",
        "Option::Some(u())",
        "Option::Some(true)",
        "Option::Bad",
        "Result::Ok(1)",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Bad(1)",
        "Point",
        "Point(1, 2)",
        "Point(x: 1)",
        "Point(y: 1, x: 2)",
        "Point(x: true, y: 1)",
        "Point(x: 1, x: 2)",
        "Color::Red",
        "Color::Red()",
        "Color::Green",
        "Color::Bad",
        "take_int(true)",
        "take_bool(1)",
        "take_int()",
        "one",
        "u",
        "id_missing_fn(1)",
        "p.missing",
        "p.x.y",
        "(1 + true)",
        "(1 == true)",
        "(-true)",
        "(!1)",
        "{ missing_inner }",
        "{ let q = missing_inner; q }",
        "if missing_cond { 1 } else { 2 }",
        "if flag { missing_then } else { 2 }",
        "if flag { 1 } else { missing_else }",
        "if flag { true } else { 1 }",
        "if flag { 1 }",
        "match Option::Some(1) { Option::Some(v) => { v }, Option::None => { 0 } }",
        "match Option::Some(1) { Option::Some(v) => { v } }",
        "match 1 { 1 => { 2 } }",
        "match missing_scrut { Option::Some(v) => { v }, Option::None => { 0 } }",
        "rfn_g(1, 1)",
    ];
    let exprs_owned: Vec<&str> = exprs.to_vec();

    let slots = [
        "let a = mix_g(1, __VAL__, true);",
        "let a = mix_g(1, 1, __VAL__);",
        "let a = gp_g(1, __VAL__, Option::Some(1));",
        "let a = gp_g(1, Point(x: 1, y: 2), __VAL__);",
        "let a: Int = mix_g(1, __VAL__, true);",
        "let a: Bool = mix_g(1, 1, __VAL__);",
        "let a = (mix_g(1, __VAL__, true));",
        "if mix_g(1, __VAL__, true) > 0 { return 1; }",
        "if bfn_g(1, __VAL__) { return 1; }",
        "return mix_g(1, __VAL__, true);",
        "return bfn_g(1, __VAL__);",
        "print(mix_g(1, __VAL__, true));",
        "let a = bfn_g(1, __VAL__) && true;",
        "let a = bfn_g(1, __VAL__) == false;",
    ];
    let mut cases = Vec::new();
    for e in &exprs_owned {
        for sh in slots {
            cases.push(sh.replace("__VAL__", e));
        }
    }
    let bad = check_cases("non_t_slot", &cases);
    assert!(
        bad.is_empty(),
        "{} non-T param slot mismatches out of {}:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
}

#[test]
fn probe_concrete_returning_template_calls_in_outer_positions() {
    let callees = [
        "rfn_g(1, 1)",
        "bfn_g(1, 1)",
        "ptn_g(1, 1)",
        "mix_g(1, 2, true)",
        "gp_g(1, Point(x: 1, y: 2), Option::Some(3))",
    ];
    let shells = [
        "let a = __VAL__;",
        "let a = (__VAL__);",
        "let a: Int = __VAL__;",
        "let a: Bool = __VAL__;",
        "let a: Point = __VAL__;",
        "let a: Option<Int> = __VAL__;",
        "let a = { __VAL__ };",
        "let a = ( { __VAL__ } );",
        "let a = if flag { __VAL__ } else { u(); };",
        "let a: Int = if flag { __VAL__ } else { 1 };",
        "let a = if flag { __VAL__ } else { __VAL__ };",
        "t = __VAL__;",
        "if __VAL__ { return 1; }",
        "while __VAL__ { break; }",
        "return __VAL__;",
        "discard __VAL__;",
        "print(__VAL__);",
        "let a = take_int(__VAL__);",
        "let a = take_bool(__VAL__);",
        "let a = take_pt(__VAL__);",
        "let a = Point(x: __VAL__, y: 1);",
        "let a = Point(x: 1, y: 1).x + __VAL__;",
        "let a = -__VAL__;",
        "let a = !__VAL__;",
        "let a = __VAL__ == 1;",
        "let a = __VAL__ == true;",
        "let a = __VAL__ && true;",
        "let a = __VAL__ || false;",
        "let a = __VAL__?;",
        "let a = (__VAL__)?;",
        "match __VAL__ { Option::Some(v) => { print(v); }, Option::None => { print(0); } }",
        "match __VAL__ { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        "match __VAL__ { _ => { print(0); } }",
        "__VAL__",
        "{ __VAL__ }",
        "(__VAL__)",
        "if flag { __VAL__ } else { u(); }",
        "loop { let _lv = __VAL__; break; }",
        "loop { break; let _lv = __VAL__; }",
    ];
    let mut cases = Vec::new();
    for c in callees {
        for sh in shells {
            cases.push(sh.replace("__VAL__", c));
        }
    }
    let bad = check_cases("concrete_ret_tpl", &cases);
    // Report up to all mismatches so CI reveals full scope of divergence.
    assert!(
        bad.is_empty(),
        "{} concrete-return template mismatches out of {}:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
}
