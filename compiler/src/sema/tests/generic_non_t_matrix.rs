//! Differential parity probe: non-`T` program fragments (statements, bindings,
//! assignments, loops, calls, shadowing, helper templates) placed inside an
//! otherwise unused `T: Copy` template must produce the exact same diagnostic
//! code, message, reason, help and repair text as an equivalent non-generic
//! function. Per `docs/design/m2/compiler.md`, positions independent of `T`
//! are checked by the ordinary checker (`PlainBridge`); any divergence means
//! a rule was either duplicated incorrectly or a placeholder leaked.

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
                let _ = (&source[*start..*end], text);
                format!("replace:{text}")
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn compare_pairs(cases: &[(&str, &str, &str)]) -> Vec<String> {
    let prelude = r#"record Point { x: Int, y: Int }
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
fn id_g<U: Copy>(v: U) -> U { v }
fn opt_g<U: Copy>(v: U) -> Option<U> { Option::Some(v) }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;
    let mut mismatches = Vec::new();
    let mut total = 0usize;
    for &(group, ret_ty, snippet) in cases {
        for (variant, body) in [
            ("raw", snippet.to_string()),
            ("scoped", format!("{{ {snippet} }}")),
        ] {
            let body = if ret_ty == "Unit" {
                format!("{body} return;")
            } else {
                body
            };
            let tail_ret = if ret_ty == "Unit" {
                ""
            } else if ret_ty == "Bool" {
                "true"
            } else if ret_ty == "Point" {
                "Point(x: 0, y: 0)"
            } else {
                "0"
            };
            let plain_src = if ret_ty == "Unit" {
                format!(
                    "{prelude}fn plain(t: Bool, flag: Bool, n: Int, p: Point) {{ {body} }}\nfn main() {{}}\n"
                )
            } else {
                format!(
                    "{prelude}fn plain(t: Bool, flag: Bool, n: Int, p: Point) -> {ret_ty} {{ {body} {tail_ret} }}\nfn main() {{}}\n"
                )
            };
            let gen_src = if ret_ty == "Unit" {
                format!(
                    "{prelude}fn gen<T: Copy>(t: T, flag: Bool, n: Int, p: Point) {{ {body} }}\nfn main() {{}}\n"
                )
            } else {
                format!(
                    "{prelude}fn gen<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> {ret_ty} {{ {body} {tail_ret} }}\nfn main() {{}}\n"
                )
            };
            total += 1;
            let dp = check_m2(&plain_src).err();
            let dg = check_m2(&gen_src).err();
            match (&dp, &dg) {
                (None, None) => {}
                (Some(x), Some(y)) => {
                    let ra = repair_texts(&plain_src, x);
                    let rb = repair_texts(&gen_src, y);
                    if x.code != y.code
                        || x.message != y.message
                        || x.reason != y.reason
                        || x.help != y.help
                        || ra != rb
                    {
                        mismatches.push(format!(
                            "TEXT {group}/{variant} | {snippet:?}:\n  P: {} | {}\n  G: {} | {}\n  help P: {}\n  help G: {}",
                            x.code, x.message, y.code, y.message, x.help, y.help
                        ));
                    }
                }
                _ => {
                    mismatches.push(format!(
                        "CODE {group}/{variant} | {snippet:?} => P={:?} ({:?}) G={:?} ({:?})",
                        dp.as_ref().map(|d| d.code),
                        dp.as_ref().map(|d| &d.message),
                        dg.as_ref().map(|d| d.code),
                        dg.as_ref().map(|d| &d.message),
                    ));
                }
            }
        }
    }
    eprintln!(
        "non-T matrix: {total} cases, {} mismatches",
        mismatches.len()
    );
    mismatches
}

#[test]
fn non_t_statements_and_scopes_match_plain_checker() {
    let cases: Vec<(&str, &str, &str)> = vec![
        ("let", "Int", "let a = 1; let b = a + 1;"),
        ("let", "Int", "let a: Int = true;"),
        ("let", "Int", "let a: Bool = 1;"),
        ("let", "Int", "let a = print(1);"),
        ("let", "Int", "let a = u();"),
        ("let", "Int", "let mut a = 1; a = true;"),
        ("let", "Int", "let mut a = true; a = 1;"),
        ("let", "Int", "let a = 1; a = 2;"),
        ("let", "Int", "missing_assign = 2;"),
        ("let", "Int", "n = 2;"),
        ("let", "Int", "let n = 1; let n = 2;"),
        ("let", "Int", "{ let n = 1; }"),
        ("let", "Int", "{ let n = 1; } let n = 2;"),
        ("let", "Int", "let t = 1;"),
        ("let", "Int", "let id_g = 1;"),
        ("let", "Int", "let one = 1;"),
        ("let", "Int", "let Point = 1;"),
        ("let", "Int", "let a = unknown_var;"),
        ("let", "Int", "let a: Int = unknown_var;"),
        ("let", "Int", "let a: Point = 1;"),
        ("let", "Int", "let a = Option::None;"),
        ("let", "Int", "let a: Option<Int> = Option::None;"),
        ("let", "Int", "let a = Option::Some(u());"),
        ("let", "Int", "let a = Option::Some(print(1));"),
        ("let", "Int", "let a = Result::Ok(1);"),
        ("let", "Int", "let a = parse_res(true);"),
        ("let", "Int", "let a = parse_res(true)?;"),
        ("let", "Int", "let a = parse_res(true) + 1;"),
        ("if", "Int", "if 1 { print(1); }"),
        (
            "if",
            "Int",
            "if flag { let x: Int = true; } else { let y: Bool = 1; }",
        ),
        ("if", "Int", "if flag { return 1; } else { return 2; }"),
        ("if", "Int", "if flag { return 1; }"),
        ("if", "Int", "if flag { break; }"),
        ("while", "Int", "while n > 0 { n = n - 1; }"),
        ("while", "Int", "while n { }"),
        ("while", "Int", "while true { break; continue; }"),
        (
            "while",
            "Int",
            "while true { if n > 0 { continue; } break; }",
        ),
        ("loop", "Int", "loop { if flag { break; } }"),
        ("loop", "Int", "break;"),
        ("loop", "Int", "continue;"),
        ("loop", "Int", "loop { loop { break; } break; }"),
        ("loop", "Int", "loop { break; continue; }"),
        ("discard", "Int", "let _v = 1;"),
        ("discard", "Int", "let _v = true;"),
        ("discard", "Int", "one();"),
        ("discard", "Int", "(one());"),
        ("discard", "Int", "print(1);"),
        ("discard", "Int", "(print(1));"),
        ("discard", "Int", "u();"),
        ("discard", "Int", "discard 1;"),
        ("discard", "Int", "discard u();"),
        ("discard", "Int", "discard print(1);"),
        ("discard", "Int", "discard parse_res(true);"),
        ("discard", "Int", "discard (one());"),
        ("call", "Int", "unknown_fn();"),
        ("call", "Int", "unknown_fn(1, missing);"),
        ("call", "Int", "let f = 1; f();"),
        ("call", "Int", "let f = true; let x = f();"),
        ("call", "Int", "let f = 1; f(1);"),
        ("call", "Int", "take_int();"),
        ("call", "Int", "take_int(1, 2);"),
        ("call", "Int", "let _v = (take_int(1, 2));"),
        ("call", "Int", "take_int(true, missing);"),
        ("call", "Int", "take_int(1, 2, 3);"),
        ("call", "Int", "take_pair(true, missing);"),
        ("call", "Int", "take_pair(1, 1);"),
        ("call", "Int", "take_pair(1);"),
        ("call", "Int", "take_int(u());"),
        ("call", "Int", "take_bool(one());"),
        ("call", "Int", "Point(1, 2);"),
        ("call", "Int", "Point();"),
        ("call", "Int", "let _c = Color::Red();"),
        ("call", "Int", "let mut one_v = 1; one_v = 2;"),
        ("call", "Int", "one();"),
        ("call", "Int", "let a = one;"),
        ("call", "Int", "let a: Int = one;"),
        ("call", "Int", "let a: Int = u;"),
        ("call", "Int", "if one { print(1); }"),
        ("call", "Int", "let a = id_g();"),
        ("call", "Int", "let a = id_g(1);"),
        ("call", "Int", "let a = id_g(true, 2);"),
        ("call", "Int", "let a = id_g(missing_arg);"),
        ("call", "Int", "let a = id_g(Option::None);"),
        ("call", "Int", "let a = opt_g(Option::None);"),
        ("call", "Int", "let a: Int = id_g(1);"),
        ("call", "Int", "let a: Bool = id_g(1);"),
        ("call", "Int", "discard id_g(1);"),
        ("call", "Int", "id_g(1);"),
        ("call", "Int", "let a = u() + 1;"),
        ("call", "Int", "let a = missing + true;"),
        ("call", "Int", "let a = missing == true;"),
        ("call", "Int", "let a = 1 == missing;"),
        ("call", "Int", "let a = missing == missing2;"),
        ("call", "Int", "let a = true + missing;"),
        ("call", "Int", "print(missing, 1);"),
        ("call", "Int", "print(one);"),
        ("call", "Int", "print(parse_res(true));"),
        (
            "match",
            "Int",
            "match n { 0 => { print(1); }, _ => { print(2); } }",
        ),
        (
            "match",
            "Int",
            "match flag { true => { print(1); }, false => { print(2); } }",
        ),
        ("match", "Int", "match n { 0 => { print(1); } }"),
        (
            "match",
            "Int",
            "match n { 0 => { print(1); }, 0 => { print(2); }, _ => {} }",
        ),
        ("match", "Int", "match p { _ => { print(1); } }"),
        (
            "match",
            "Int",
            "match Color::Red { Color::Red => { print(1); }, Color::Green(v) => { print(v); } }",
        ),
        (
            "match",
            "Int",
            "match Color::Red { Color::Red => { print(1); }, Color::Green(v) => { let x: Int = true; print(v); } }",
        ),
        (
            "match",
            "Int",
            "match parse_res(flag) { Result::Ok(v) => { let x: Int = true; print(v); }, Result::Err(e) => { print(0); } }",
        ),
        (
            "match",
            "Int",
            "match Option::Some(1) { Option::Some(v) => { let x: Int = true; print(v); }, Option::None => { print(0); } }",
        ),
        (
            "match",
            "Int",
            "match Option::Some(1) { Option::Some(v) => { print(v); } }",
        ),
        (
            "match",
            "Int",
            "match Color::Red { Color::Green(v) => { print(v); } }",
        ),
        ("unit_ret", "Unit", "let x: Int = true;"),
        ("unit_ret", "Unit", "return 1;"),
        ("unit_ret", "Unit", "return true;"),
        ("unit_ret", "Unit", "return one();"),
        ("unit_ret", "Unit", "return u();"),
        ("bool_ret", "Bool", "return 1;"),
        ("bool_ret", "Bool", "return parse_res(true);"),
        ("int_ret", "Int", "return true;"),
        ("int_ret", "Int", "return u();"),
        ("int_ret", "Int", "return Option::Some(1);"),
        ("int_ret", "Point", "return 1;"),
    ];
    let mismatches = compare_pairs(&cases);
    assert!(
        mismatches.is_empty(),
        "NON-T MATRIX mismatches {}:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}

#[test]
fn bare_template_name_used_as_value_is_e1008_not_undefined_e1001() {
    // Template names live in the generic namespace; referencing one as a
    // value reports E1008 (a function name cannot be a value), never E1001.
    for decl in ["let a = id_g;", "let b: Int = id_g;"] {
        let src = format!(
            "fn id_g<U: Copy>(v: U) -> U {{ v }}\nfn outer<T: Copy>(t: T) -> Int {{\n    {decl}\n    0\n}}\nfn main() {{}}"
        );
        let d = check_m2(&src).expect_err("expected bare template name to be rejected");
        assert_eq!(d.code, "E1008", "decl={decl}: {d:?}");
        assert!(d.message.contains("`id_g`"), "{d:?}");
    }
}
