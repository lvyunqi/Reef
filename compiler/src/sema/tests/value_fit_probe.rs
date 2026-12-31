//! Temporary differential probe for value-position fit and callee checks.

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
record Deep { p: Point, flag: Bool }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn one() -> Int { 1 }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_pair(a: Int, b: Bool) -> Int { a }
fn take_pt(p: Point) -> Int { p.x }
fn take_opt(o: Option<Int>) -> Int { 1 }
fn take_unit(u: Int) {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn mix_g<T: Copy>(v: T, n: Int, b: Bool) -> Int { let k = v; let m = n; m }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn mix_g(v: Int, n: Int, b: Bool) -> Int { let k = v; let m = n; m }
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

fn run_group(label: &str, bodies: &[String], ret: &str) -> Vec<(String, Vec<String>)> {
    let mut buckets: Vec<(String, Vec<String>)> = Vec::new();
    for body in bodies {
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, mut m: Int, mut b: Bool, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, mut m: Int, mut b: Bool, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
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
                "{label} | {body}\n  P: {}\n  G: {}",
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
    buckets
}

fn finish(label: &str, groups: Vec<(String, Vec<(String, Vec<String>)>, usize)>) {
    let mut sum = 0usize;
    let mut out = String::new();
    for (name, buckets, n) in &groups {
        let real: usize = buckets.iter().map(|(_, v)| v.len()).sum();
        sum += real;
        out.push_str(&format!("=== {name}: {real} / {n} ===\n"));
        for (k, v) in buckets {
            out.push_str(&format!("BUCKET {k} count={}\n", v.len()));
            for item in v.iter().take(3) {
                out.push_str(item);
                out.push('\n');
            }
        }
    }
    assert!(sum == 0, "{label}: {sum} mismatches:{out}");
}
#[test]
fn probe_call_and_field_value_fit() {
    let vals = [
        "gb(1)",
        "gi(1)",
        "gu(1)",
        "gp(1)",
        "print(1)",
        "(print(1))",
        "print(gi(1))",
        "(gu(1))",
        "if flag { gu(1) } else { u() }",
        "if flag { gb(1) } else { true }",
        "if flag { true } else { gb(1) }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); }",
        "gr(1)",
        "parse_res(true)",
        "Option::Some(1)",
        "Point(x: 1, y: 2)",
        "missing_v",
    ];
    let mut bodies = Vec::new();
    for v in vals {
        for s in [
            "let a = take_int(E);",
            "let a = take_bool(E);",
            "let a = take_opt(E);",
            "let a = take_unit(E);",
            "let a = take_pair(1, E);",
            "let a = take_pair(E, true);",
            "let a = mix_g(1, E, true);",
            "let a = mix_g(1, 1, E);",
            "let a = Point(x: E, y: 2);",
            "let a = Point(x: 1, y: E);",
            "let a = Deep(p: Point(x: E, y: 1), flag: true);",
        ] {
            bodies.push(s.replace('E', v));
        }
    }
    let g1 = run_group("fit", &bodies, "Int");
    finish(
        "fit",
        vec![("fit".to_string(), g1, bodies.len())],
        bodies.len(),
    );
}

#[test]
fn probe_assign_and_discard() {
    let vals = [
        "gu(1)",
        "(gu(1))",
        "((gu(1)))",
        "gb(1)",
        "gi(1)",
        "gr(1)",
        "(gr(1))",
        "parse_res(true)",
        "print(1)",
        "(print(1))",
        "print(gi(1))",
        "gu(1).x",
        "if flag { gi(1) } else { gr(1) }",
        "if flag { gr(1) } else { parse_res(false) }",
    ];
    let mut bodies = Vec::new();
    for v in vals {
        for s in [
            "m = E;",
            "b = E;",
            "discard E;",
            "E;",
            "{ let k = gi(1); E }\nprint(1);",
            "if flag { E; }",
            "while flag { E; break; }",
        ] {
            bodies.push(s.replace('E', v));
        }
    }
    let g = run_group("assign_discard", &bodies, "Int");
    finish(
        "assign_discard",
        vec![("ad".to_string(), g, bodies.len())],
        bodies.len(),
    );
}

#[test]
fn probe_option_payload_and_callee() {
    let vals = [
        "gu(1)",
        "gb(1)",
        "gi(1)",
        "print(1)",
        "(print(1))",
        "if flag { gu(1) } else { u() }",
        "if flag { gb(1) } else { true }",
        "{ let k = gi(1); gu(1) }",
        "{ let k = gi(1); true }",
        "Option::None",
        "Option::Some(gi(1))",
        "gr(1)",
        "missing_o",
    ];
    let mut bodies = Vec::new();
    for v in vals {
        for s in [
            "let a: Option<Int> = Option::Some(E);",
            "let a = Option::Some(E);",
            "let a = take_opt(Option::Some(E));",
            "let a: Option<Option<Int>> = Option::Some(Option::Some(E));",
            "let a = Option::Some(if flag { E } else { gi(1) });",
            "let a: Option<Int> = Option::Some(if flag { E } else { gi(1) });",
        ] {
            bodies.push(s.replace('E', v));
        }
    }
    let g1 = run_group("opt_payload", &bodies, "Int");

    let callees = [
        "p",
        "flag",
        "m",
        "t",
        "u",
        "one",
        "Point",
        "Color",
        "Color::Red",
        "missing_callee",
        "if flag { p } else { p }",
        "{ let k = gi(1); p }",
        "gu(1)",
    ];
    let mut cbodies = Vec::new();
    for c in callees {
        for s in [
            "let a = E(1);",
            "let a = E();",
            "let a = E;",
            "let a = { E }(1);",
        ] {
            if c == "t" {
                cbodies.push(s.replace('E', "gi(1)"));
            } else {
                cbodies.push(s.replace('E', c));
            }
        }
    }
    // Ensure template param `t` called as function is non-bridged:
    cbodies.push("let a = t(1);".to_string());
    cbodies.push("t(1);".to_string());
    let g2 = run_group("callee", &cbodies, "Int");
    finish(
        "opt_callee",
        vec![
            ("opt".to_string(), g1, bodies.len()),
            ("callee".to_string(), g2, cbodies.len()),
        ],
        bodies.len() + cbodies.len(),
    );
}
