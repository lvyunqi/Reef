//! Golden differential tests for non-bridgeable template calls whose
//! parameter and return types are concrete. Calling a generic template makes
//! `PlainBridge` decline the surrounding expression, so template precheck
//! walks it itself; because the call site text is byte-identical to the
//! plain non-generic call, the precheck diagnostic (code, message, reason,
//! help, line/column, repairs) must match the ordinary `Checker` verbatim.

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
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn one() -> Int { 1 }
fn flag_fn() -> Bool { true }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn rget_g<T: Copy>(x: T) -> Result<Int, ParseError> {
    let keep = x;
    parse_res(true)
}
fn val_g<T: Copy>(x: T) -> Int {
    let keep = x;
    1
}
fn opt_int_g<T: Copy>(x: T) -> Option<Int> {
    let keep = x;
    Option::Some(1)
}
fn unit_g<T: Copy>(x: T) {
    let keep = x;
}
fn bool_g<T: Copy>(x: T) -> Bool {
    let keep = x;
    true
}
fn mix_g<T: Copy>(v: T, n: Int, b: Bool) -> T {
    let k = n;
    v
}
"#;

const PLAIN_DECLS: &str = r#"fn rget_g(x: Int) -> Result<Int, ParseError> {
    let keep = x;
    parse_res(true)
}
fn val_g(x: Int) -> Int {
    let keep = x;
    1
}
fn opt_int_g(x: Int) -> Option<Int> {
    let keep = x;
    Option::Some(1)
}
fn unit_g(x: Int) {
    let keep = x;
}
fn bool_g(x: Bool) -> Bool {
    let keep = x;
    true
}
fn mix_g(v: Int, n: Int, b: Bool) -> Int {
    let k = n;
    v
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

fn run_matrix(label: &str, cases: &[&str]) -> Vec<String> {
    let mut bad = Vec::new();
    for &body in cases {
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

#[test]
fn non_bridge_result_template_calls_match_plain_everywhere() {
    let base = [
        "let a = rget_g(1);",
        "let a = (rget_g(1));",
        "let a = ((rget_g(1)));",
        "let a: Int = rget_g(1);",
        "let a: Int = (rget_g(1));",
        "let a = { rget_g(1) };",
        "let a = { (rget_g(1)) };",
        "let a = if flag { rget_g(1) } else { rget_g(2) };",
        "let a: Int = if flag { rget_g(1) } else { rget_g(2) };",
        "let a = match Option::Some(1) { Option::Some(v) => rget_g(v), Option::None => parse_res(false) };",
        "let a: Int = match Option::Some(1) { Option::Some(v) => rget_g(v), Option::None => parse_res(false) };",
        "let a = rget_g(1) + 1;",
        "let a = (rget_g(1)) + 1;",
        "let a = 1 + rget_g(1);",
        "let a = take_int(rget_g(1));",
        "let a = take_int((rget_g(1)));",
        "if rget_g(1) { return 1; }",
        "while rget_g(1) { break; }",
        "match rget_g(1) { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        "return rget_g(1);",
        "return (rget_g(1));",
        "return { rget_g(1) };",
        "discard (rget_g(1));",
        "discard rget_g(1);",
        "discard { rget_g(1) };",
        "print(rget_g(1));",
        "print((rget_g(1)));",
        "let a = (rget_g(1))?;",
        "let a = rget_g(1)?;",
        "let a = if flag { return 1; rget_g(1) } else { 2 };",
        "let a = if flag { loop { break; } rget_g(1) } else { 2 };",
        "let a: Option<Int> = Option::Some(rget_g(1));",
        "let a = mix_g(1, rget_g(1), true);",
        "let a = mix_g(1, (rget_g(1)), true);",
        "let a = mix_g(rget_g(1), 1, true);",
    ];
    let exprs = [
        "rget_g(1)",
        "(rget_g(1))",
        "((rget_g(1)))",
        "{ rget_g(1) }",
        "{ (rget_g(1)) }",
        "if flag { rget_g(1) } else { rget_g(2) }",
        "if flag { return 1; } else { rget_g(2) }",
        "match Option::Some(1) { Option::Some(v) => rget_g(v), Option::None => rget_g(2) }",
    ];
    let mut owned: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    for e in exprs {
        for sh in [
            "E",
            "{ E }",
            "let _w = E;",
            "let _w: Int = E;",
            "let _w = (E);",
            "let _w = { E };",
            "if flag { E }",
            "if flag { E return 1; }",
            "if flag { return 1; E }",
            "loop { E }",
            "loop { E break; }",
            "loop { break; E }",
            "match Option::Some(1) { Option::Some(v) => { E }, Option::None => {} }",
            "match Option::Some(1) { Option::Some(v) => { E return 1; }, Option::None => {} }",
            "match Option::Some(1) { Option::Some(v) => { let z = 1; E }, Option::None => {} }",
        ] {
            owned.push(sh.replace("E", e));
        }
    }
    let all: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
    let bad = run_matrix("rget", &all);
    if !bad.is_empty() {
        panic!(
            "{} mismatches out of {}:\n{}",
            bad.len(),
            all.len(),
            bad.join("\n")
        );
    }
}

#[test]
fn non_bridge_concrete_template_calls_match_plain_everywhere() {
    let exprs = [
        "val_g(1)",
        "(val_g(1))",
        "((val_g(1)))",
        "val_g(missing_x)",
        "val_g(true)",
        "val_g(1, 2)",
        "val_g()",
        "bool_g(true)",
        "bool_g(1)",
        "opt_int_g(1)",
        "unit_g(1)",
        "unit_g()?",
        "bool_g(true)?",
        "opt_int_g(1)?",
    ];
    let mut cases: Vec<String> = Vec::new();
    for e in exprs {
        for sh in [
            "let a = E;",
            "let a: Int = E;",
            "let a: Bool = E;",
            "t = E;",
            "if E { return 1; }",
            "while E { break; }",
            "return E;",
            "discard E;",
            "print(E);",
            "take_int(E);",
            "take_bool(E);",
            "let p = Point(x: E, y: 1);",
            "let a = E + 1;",
            "let a = 1 + E;",
            "let a = -E;",
            "let a = !E;",
            "let a = E == 1;",
            "let a = E == true;",
            "let a = E && true;",
            "let a = (E)?;",
            "let a = E?;",
            "match E { Option::Some(v) => { print(v); }, Option::None => { print(0); } }",
            "let a = { E };",
            "let a = if flag { E } else { 1 };",
            "let a = match Option::Some(1) { Option::Some(v) => E, Option::None => 2 };",
        ] {
            cases.push(sh.replace("E", e));
        }
        cases.push(e.to_string());
        cases.push(format!("{{{e}}}"));
        cases.push(format!("if flag {{ {e} }}"));
        cases.push(format!("if flag {{ return 1; }} else {{ {e} }}"));
    }
    let refs: Vec<&str> = cases.iter().map(|s| s.as_str()).collect();
    let bad = run_matrix("concrete_tpl", &refs);
    if !bad.is_empty() {
        panic!(
            "{} mismatches out of {}:\n{}",
            bad.len(),
            refs.len(),
            bad.join("\n")
        );
    }
}

#[test]
fn non_bridge_mix_template_non_t_params_match_plain() {
    let exprs = [
        "missing_n",
        "true",
        "u()",
        "rget_g(1)",
        "(rget_g(1))",
        "Option::Some(1)",
        "Option::None(1)",
        "Point(x: 1)",
        "1",
    ];
    let mut cases: Vec<String> = Vec::new();
    for e in exprs {
        for sh in [
            "let a = mix_g(1, E, true);",
            "let a = mix_g(1, 1, E);",
            "let a = mix_g(E, 1, true);",
            "let a = mix_g(t, E, true);",
        ] {
            cases.push(sh.replace("E", e));
        }
    }
    let refs: Vec<&str> = cases.iter().map(|s| s.as_str()).collect();
    let bad = run_matrix("mix_g", &refs);
    if !bad.is_empty() {
        panic!(
            "{} mix_g mismatches out of {}:\n{}",
            bad.len(),
            refs.len(),
            bad.join("\n")
        );
    }
}
