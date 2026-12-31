//! Differential and regression tests for field projection (`base.name`)
//! checks in template precheck when the surrounding expression cannot be
//! delegated to `PlainBridge` (for example a base that calls a generic
//! template or a branch mixing template calls with concrete values).
//!
//! Ordinary `Checker::check_field` checks the base in `Context::Value`
//! (a non-record base reports `E1119` at `name_loc`, never `E1105`), then
//! checks the record type (`E1119`) and field existence (`E1117`) before
//! propagating the projected field's type into enclosing operators, `let`
//! initializers and return positions. Precheck resolves the same base type
//! (including block/`if`/`match` value types and nested field projections)
//! without substituting placeholders for `T`-dependent values.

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
record BoxP { inner: Point, ok: Bool }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn one() -> Int { 1 }
fn take_int(x: Int) -> Int { x }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gbp<T: Copy>(x: T) -> BoxP { let k = x; BoxP(inner: Point(x: 1, y: 2), ok: true) }
fn gc<T: Copy>(x: T) -> Color { let k = x; Color::Green(1) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g<T: Copy>(v: T, n: Int) -> Int { let k = v; n }
fn tbool_g<T: Copy>(v: T, b: Bool) -> Bool { let k = v; b }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gbp(x: Int) -> BoxP { let k = x; BoxP(inner: Point(x: 1, y: 2), ok: true) }
fn gc(x: Int) -> Color { let k = x; Color::Green(1) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g(v: Int, n: Int) -> Int { let k = v; n }
fn tbool_g(v: Int, b: Bool) -> Bool { let k = v; b }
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

fn shells_for_e() -> Vec<&'static str> {
    vec![
        "let a = E;",
        "let a: Int = E;",
        "let a: Bool = E;",
        "let a: Point = E;",
        "return E;",
        "print(E);",
        "discard E;",
        "if E { return 1; }",
        "while E { break; }",
        "let a = tint_g(1, E);",
        "let a = tbool_g(1, E);",
        "let a = take_int(E);",
        "{ E }\nprint(1);",
        "if flag { E }\nprint(1);",
        "if flag { E } else { print(1); }\nprint(1);",
        "let a = E + 1;",
        "let a = E == 1;",
        "let a = -E;",
        "let a = !E;",
    ]
}

#[test]
fn field_projection_unbridged_matrix_matches_plain() {
    let bases = [
        "gp(1)",
        "(gp(1))",
        "gu(1)",
        "gi(1)",
        "gb(1)",
        "go(1)",
        "gc(1)",
        "gr(1)",
        "gbp(1)",
        "gbp(1).inner",
        "gbp(1).missing_outer",
        "gbp(1).ok",
        "if flag { p } else { gp(1) }",
        "if flag { 1 } else { gi(1) }",
        "if flag { true } else { gb(1) }",
        "if flag { gu(1) } else { u() }",
        "{ let k = gi(1); p }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); if flag { 1 } else { 2 } }",
        "{ let k = gi(1); gp(1) }",
        "{ let k = gi(1); }",
        "(if flag { gp(1) } else { p }).x",
        "(if flag { gp(1) } else { p }).inner",
        "match n { 0 => { p }, _ => { gp(1) } }",
        "match n { 0 => { 1 }, _ => { gi(1) } }",
        "match n { 0 => { gp(1) }, _ => { gu(1) } }",
        "if flag { return 1; } else { gi(1) }",
        "if flag { p } else { gp(1) }.missing_f",
        "p",
        "print(1)",
        "parse_res(true)",
    ];
    let mut exprs = Vec::new();
    for b in bases {
        for f in ["x", "y", "missing_f"] {
            exprs.push(format!("{b}.{f}"));
            exprs.push(format!("({b}).{f}"));
        }
    }
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in shells_for_e() {
            bodies.push(sh.replace('E', e));
        }
    }
    let mut bad = run_bodies("field_shells", &bodies, "Int");
    let mut tail_bodies = Vec::new();
    for e in &exprs {
        tail_bodies.push(e.clone());
        tail_bodies.push(format!("({e})"));
    }
    bad.extend(run_bodies("field_tail", &tail_bodies, "Int"));
    assert!(
        bad.is_empty(),
        "{} field projection mismatches out of {}:\n{}",
        bad.len(),
        bodies.len() + tail_bodies.len(),
        bad.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn unbridged_unit_field_base_reports_e1119_at_field_name() {
    let source = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    let a = gu(1).x;\n    0\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&source).expect_err("unit base field must fail");
    let expected_idx = source.lines().position(|l| l.contains("gu(1).x")).unwrap();
    let expected_line = (expected_idx + 1) as u64;
    let line_text = source.lines().nth(expected_idx).unwrap();
    let expected_col = (line_text.find("x;").unwrap() + 1) as u64;
    assert_eq!(d.code, "E1119");
    assert_eq!(d.location.line, expected_line);
    assert_eq!(d.location.column, expected_col);

    let ret_source = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    return gu(1).x;\n}}\nfn main() {{}}\n"
    );
    let d2 = check_m2(&ret_source).expect_err("unit base field in return must fail");
    assert_eq!(d2.code, "E1119");
    assert_eq!(d2.location.line, expected_line);
    let ret_col = ("    return gu(1).".len()) as u64 + 1;
    assert_eq!(d2.location.column, ret_col);
}

#[test]
fn symbolic_t_base_field_access_keeps_e1137_rule() {
    let source = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    t.x\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&source).expect_err("field access on T must fail E1137");
    assert_eq!(d.code, "E1137");
}
