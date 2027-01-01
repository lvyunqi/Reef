//! Differential parity sweep for non-bridged `case` payload positions and
//! deeply parenthesised value positions (when a sibling argument or operand
//! calls a generic template, so `PlainBridge` cannot take over). Compares
//! diagnostic code, location, message, reason, help, sibling operand and
//! repair texts against the identical `T = Int` non-generic function.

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

fn fmt_diag(src: &str, d: Option<&Diagnostic>) -> String {
    match d {
        None => "OK".to_string(),
        Some(d) => format!(
            "{} L{}:{} | {}\n     reason: {}\n     help: {}\n     repairs: {:?}\n     sibling_operand: {}",
            d.code,
            d.location.line,
            d.location.column,
            d.message,
            d.reason,
            d.help,
            repair_texts(src, d),
            d.sibling_operand
        ),
    }
}

const COMMON: &str = r#"record Point { x: Int, y: Int }
variant Wrap { W(Int), U, B(Bool) }
variant ParseError { InvalidDigit }
fn u() {}
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn mix_g<T: Copy>(v: T, n: Int, b: Bool) -> Int { let k = v; let m = n; let f = b; m }
"#;

fn check_bodies(label: &str, bodies: &[String], ret: &str) {
    let mut bad = Vec::new();
    for raw_body in bodies {
        let body_owned = if raw_body.trim().ends_with(';') && ret != "Unit" {
            format!("{raw_body}\nreturn 0;")
        } else if raw_body.trim().ends_with(';') && ret == "Unit" {
            raw_body.clone()
        } else if ret == "Unit" {
            format!("{raw_body}\n;")
        } else {
            raw_body.clone()
        };
        // Avoid raw trailing `;` parse issues: normalize statement vs tail cleanly.
        let body_owned = if raw_body.trim().ends_with(';') || raw_body.trim().starts_with("let ") {
            let fallback = if ret == "Bool" {
                "true"
            } else if ret == "Unit" {
                "print(0);"
            } else {
                "0"
            };
            format!("{raw_body}\n{fallback}")
        } else {
            raw_body.clone()
        };
        let plain_ret = ret;
        let plain_decl = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn mix_g(v: Int, n: Int, b: Bool) -> Int { let k = v; let m = n; let f = b; m }
"#;
        let plain_sig = if ret == "Unit" {
            format!("fn probe(flag: Bool) -> Int")
        } else {
            format!("fn probe(flag: Bool) -> {plain_ret}")
        };
        let plain_body = if ret == "Unit" {
            format!("{}\n0", body_owned)
        } else {
            body_owned
        };
        let plain_src = format!(
            "{COMMON}{plain_decl}{plain_sig} {{\nlet mut m = 0;\nlet mut b = true;\n{plain_body}\n}}\nfn main() {{}}\n"
        );
        let gen_sig = if ret == "Unit" {
            "fn probe<T: Copy>(t: T, flag: Bool) -> Int".to_string()
        } else {
            format!("fn probe<T: Copy>(t: T, flag: Bool) -> {ret}")
        };
        let gen_body = if ret == "Unit" {
            format!("{}\n0", body_owned)
        } else {
            body_owned
        };
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}{gen_sig} {{\nlet mut m = 0;\nlet mut b = true;\n{gen_body}\n}}\nfn main() {{}}\n"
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
                "{label} | {body_owned}\n  P: {}\n  G: {}",
                fmt_diag(&plain_src, dp.as_ref()),
                fmt_diag(&gen_src, dg.as_ref())
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{label}: {} mismatches out of {}:\n{}",
        bad.len(),
        bodies.len(),
        bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
    );
}

fn check_all_ret(label: &str, raw_bodies: &[String]) {
    for ret in ["Int", "Bool", "Point"] {
        check_bodies(label, raw_bodies, ret);
    }
}

#[test]
fn case_payload_values_in_nonbridged_calls_match_plain() {
    let vals = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gr(1)",
        "print(1)",
        "true",
        "Point(x: 1, y: 2)",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); 1 }",
        "if flag { 1 } else { true }",
        "if flag { true } else { 1 }",
        "u()",
        "missing_case_val",
        "Option::Some(1)",
        "Wrap::U",
    ];
    let mut bodies = Vec::new();
    for v in vals {
        for s in [
            "let a = Wrap::W(__VAL__);",
            "let a = mix_g(Wrap::W(__VAL__), 1, flag);",
            "let a = Wrap::U(__VAL__);",
            "let a = Point(x: mix_g(1, 2, flag), y: __VAL__);",
            "return Wrap::W(__VAL__).missing;",
        ] {
            bodies.push(s.replace("__VAL__", v));
        }
    }
    check_bodies("case_payload", &bodies, "Int");
}

#[test]
fn deeply_parenthesised_values_in_unbridged_positions_match_plain() {
    let vals = [
        "gb(1)",
        "gu(1)",
        "gr(1)",
        "gi(1)",
        "parse_res(true)",
        "u()",
        "print(1)",
        "true",
        "if flag { 1 } else { true }",
        "{ let k = gi(1); }",
    ];
    let mut bodies = Vec::new();
    for v in vals {
        for s in [
            "let a: Int = (((__VAL__)));",
            "let a: Bool = (((__VAL__)));",
            "let a: Point = (((__VAL__)));",
            "m = (((__VAL__)));",
            "b = (((__VAL__)));",
            "return (((__VAL__)));",
            "(take_int(((__VAL__))))",
            "(Point(x: ((__VAL__)), y: mix_g(1, 2, flag)))",
            "(Wrap::W((__VAL__)))",
            "let a = Wrap::W((( (__VAL__) )));",
        ] {
            bodies.push(s.replace("__VAL__", v));
        }
    }
    check_all_ret("paren_pos", &bodies);
}

#[test]
fn binary_comparison_groups_in_nonbridged_contexts_match_plain() {
    let pairs = [
        ("gb(1)", "1"),
        ("1", "gb(1)"),
        ("gi(1)", "true"),
        ("true", "gi(1)"),
        ("gb(1)", "true"),
        ("gi(1)", "1"),
        ("gu(1)", "1"),
        ("gr(1)", "1"),
    ];
    let ops = ["==", "!=", "<", "&&", "||"];
    let mut bodies = Vec::new();
    for (l, r) in pairs {
        for op in ops {
            for expr in [
                format!("({l}) {op} ({r})"),
                format!("((({l}))) {op} ({r})"),
                format!("({l}) {op} (({r}))"),
            ] {
                for s in [
                    "let a = __E__;",
                    "let a: Bool = __E__;",
                    "if __E__ { return 1; }",
                    "discard __E__;",
                    "print(__E__);",
                    "__E__",
                ] {
                    bodies.push(s.replace("__E__", &expr));
                }
            }
        }
    }
    check_bodies("bin_groups", &bodies, "Int");
}
