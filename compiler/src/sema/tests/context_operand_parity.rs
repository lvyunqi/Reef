//! Differential regression tests for precheck operand contexts on
//! non-`PlainBridge` expressions: unannotated `let` initializers
//! (`Context::Init`), deep unary/binary operands (including unit-typed
//! sibling template calls in `==` / `+` / `&&` hints), `print` arguments and
//! nesting, field projection chains, and assignment right-hand sides.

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
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn parse_bool_res(b: Bool) -> Result<Bool, ParseError> {
    if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) }
}
fn opt_int(b: Bool) -> Option<Int> {
    if b { Option::Some(1) } else { Option::None }
}
fn take_i(x: Int) -> Int { x }
fn take_b(b: Bool) -> Bool { b }
fn take_u(x: Int) {}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
"#;
const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
"#;

fn fmt_diag(src: &str, d: Option<&Diagnostic>) -> String {
    match d {
        None => "OK".to_string(),
        Some(d) => format!(
            "{} L{}:{} | {} | reason: {} | help: {} | sib: {} | repairs: {:?}",
            d.code,
            d.location.line,
            d.location.column,
            d.message,
            d.reason,
            d.help,
            d.sibling_operand,
            repair_texts(src, d)
        ),
    }
}

type Buckets = Vec<(String, usize, Vec<String>)>;

fn run_multi(
    _label: &str,
    exprs: &[String],
    shells: &[&str],
    rets: &[&str],
    buckets: &mut Buckets,
) {
    for ret in rets {
        let retsig = if ret.is_empty() {
            String::new()
        } else {
            format!(" -> {ret}")
        };
        let end_tail = match *ret {
            "" => "print(0);",
            "Bool" => "return false;",
            "Point" => "return Point(x: 1, y: 2);",
            _ => "return 0;",
        };
        for e in exprs {
            for sh in shells {
                let raw = sh.replace("__V__", e);
                let t = raw.trim();
                let block_like = (t.ends_with('}')
                    && !t.starts_with("let ")
                    && !t.starts_with("return ")
                    && !t.starts_with("discard "))
                    || t.starts_with("loop ")
                    || t.starts_with("while ");
                let body = if t.ends_with(';') || block_like {
                    format!("{raw}\n{end_tail}")
                } else {
                    raw
                };
                let plain_src = format!(
                    "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int){retsig} {{\nlet mut m = 0;\nlet mut b: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
                );
                let gen_src = format!(
                    "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int){retsig} {{\nlet mut m = 0;\nlet mut b: Bool = true;\n{body}\n}}\nfn main() {{}}\n"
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
                        "[ret={ret}] {body}\n  P: {}\n  G: {}",
                        fmt_diag(&plain_src, dp.as_ref()),
                        fmt_diag(&gen_src, dg.as_ref())
                    );
                    if let Some(bk) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
                        bk.1 += 1;
                        if bk.2.len() < 3 {
                            bk.2.push(entry);
                        }
                    } else {
                        buckets.push((key, 1, vec![entry]));
                    }
                }
            }
        }
    }
}

fn assert_empty(label: &str, b: Buckets) {
    if b.is_empty() {
        return;
    }
    let mut out = format!("=== {label} ===\n");
    for (k, cnt, items) in b {
        out.push_str(&format!("BUCKET {k} count={cnt}\n"));
        for it in items {
            out.push_str(&it);
            out.push('\n');
        }
    }
    assert!(
        out.is_empty(),
        "{}",
        out.chars().take(24000).collect::<String>()
    );
}

#[test]
fn unannotated_let_init_context_matches_plain() {
    let mut b = Vec::new();
    let exprs: Vec<String> = [
        "gu(1)",
        "u()",
        "(gu(1))",
        "print(1)",
        "(print(1))",
        "missing_v",
        "if flag { gu(1) } else { u() }",
        "if flag { gu(1) } else { gi(1) }",
        "if flag { print(1) } else { print(2) }",
        "{ let k = gi(1); gu(1) }",
        "{ let k = gi(1); }",
        "if flag { gi(1) } else { 2 }",
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "gr(1)",
        "go(1)",
        "Option::None",
        "Option::Some(gi(1))",
        "Option::Some(gu(1))",
        "Result::Ok(gi(1))",
        "Point(x: gu(1), y: 1)",
        "Point(x: 1, y: gb(1))",
        "-gu(1)",
        "!gu(1)",
        "gu(1) + 1",
        "gu(1) == 1",
        "gr(1)?",
        "gi(1)?",
        "gu(1).x",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let shells = [
        "let a = __V__;",
        "let a = (__V__);",
        "if flag { let a = __V__; }",
    ];
    run_multi("t1_let_init", &exprs, &shells, &["Int", "Bool"], &mut b);
    assert_empty("t1_unannotated_let_context_init", b);
}

#[test]
fn unary_binary_deep_operands_and_unit_siblings_match_plain() {
    let mut b = Vec::new();
    let atoms = [
        "gu(1)",
        "gi(1)",
        "gb(1)",
        "u()",
        "gr(1)",
        "parse_res(true)",
        "gp(1)",
        "go(1)",
        "missing_v",
        "print(1)",
        "if flag { gu(1) } else { gi(1) }",
        "if flag { gi(1) } else { true }",
        "{ let k = gi(1); gu(1) }",
        "{ let k = gi(1); return 1; }",
        "Option::None",
    ];
    let mut exprs = Vec::new();
    for a in atoms {
        if !a.starts_with("if ") && !a.starts_with('{') {
            exprs.push(format!("-{a}"));
            exprs.push(format!("!{a}"));
        }
        exprs.push(format!("-({a})"));
        exprs.push(format!("!({a})"));
        for (l, rr) in [
            (format!("{a}"), "u()".to_string()),
            ("u()".to_string(), format!("{a}")),
            (format!("{a}"), "gu(1)".to_string()),
            ("gu(1)".to_string(), format!("{a}")),
        ] {
            exprs.push(format!("({l}) == {rr}"));
            exprs.push(format!("{l} == ({rr})"));
            exprs.push(format!("({l}) + {rr}"));
            exprs.push(format!("{l} + ({rr})"));
        }
        for other in ["1", "true", "gu(1)", "u()", "gi(1)", "gb(1)"] {
            exprs.push(format!("({a}) + {other}"));
            exprs.push(format!("{other} + ({a})"));
            exprs.push(format!("({a}) == {other}"));
            exprs.push(format!("{other} == ({a})"));
            exprs.push(format!("({a}) && {other}"));
        }
    }
    let shells = [
        "let a = __V__;",
        "let a: Int = __V__;",
        "let a: Bool = __V__;",
        "return __V__;",
        "print(__V__);",
        "if __V__ { return 0; }",
        "__V__",
        "let a = take_i(__V__);",
    ];
    run_multi("t2_unary_binary", &exprs, &shells, &["Int", "Bool"], &mut b);
    assert_empty("t2_unary_binary_deep_operands", b);
}

#[test]
fn print_arguments_and_nesting_unbridged_match_plain() {
    let mut b = Vec::new();
    let args = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gp(1)",
        "gr(1)",
        "go(1)",
        "u()",
        "print(1)",
        "(print(1))",
        "(gu(1))",
        "print(gi(1))",
        "print(print(1))",
        "if flag { gi(1) } else { gu(1) }",
        "{ let k = gi(1); print(1) }",
        "{ let k = gi(1); gu(1) }",
        "Option::None",
        "missing_p",
        "\"ok\"",
        "(\"ok\")",
    ];
    let mut exprs = Vec::new();
    for a in args {
        exprs.push(format!("print({a})"));
        exprs.push(format!("print({a}, {a})"));
        exprs.push(format!("print({a}, gi(1))"));
        exprs.push(format!("print(gi(1), {a})"));
    }
    let shells = [
        "__V__;",
        "{ __V__ }",
        "if flag { __V__ }",
        "let a = __V__;",
        "return __V__;",
        "if __V__ { print(1); }",
        "__V__",
        "print(__V__);",
    ];
    run_multi("t3_print", &exprs, &shells, &["Int", ""], &mut b);
    assert_empty("t3_print_arguments_and_nesting", b);
}

#[test]
fn field_projection_chain_positions_match_plain() {
    let mut b = Vec::new();
    let bases = [
        "gp(1)",
        "Point(x: 1, y: 2)",
        "(gp(1))",
        "gu(1)",
        "gb(1)",
        "gr(1)",
        "if flag { gp(1) } else { Point(x: 3, y: 4) }",
        "{ let k = gi(1); Point(x: 5, y: 6) }",
        "missing_b",
        "Point(x: 1, y: 2).x",
        "gp(1).missing_field",
        "match opt_int(true) { Option::None => { Point(x: 1, y: 2) }, Option::Some(v) => { gp(1) } }",
    ];
    let mut exprs = Vec::new();
    for base in bases {
        for f in ["x", "y", "inner", "missing_f"] {
            exprs.push(format!("{base}.{f}"));
            exprs.push(format!("({base}).{f}"));
        }
    }
    let shells = [
        "let a = __V__;",
        "let a: Int = __V__;",
        "print(__V__);",
        "return __V__;",
        "__V__",
        "-__V__",
        "let a = __V__ + 1;",
    ];
    run_multi("t4_field", &exprs, &shells, &["Int", "Point"], &mut b);
    assert_empty("t4_field_chain_and_method_positions", b);
}

#[test]
fn assignment_rhs_contexts_match_plain() {
    let mut b = Vec::new();
    let vals: Vec<String> = [
        "gu(1)",
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "gr(1)",
        "print(1)",
        "(print(1))",
        "if flag { gu(1) } else { u() }",
        "if flag { gi(1) } else { 2 }",
        "{ let k = gi(1); }",
        "{ let k = gi(1); true }",
        "missing_a",
        "gu(1) + 1",
        "let mut m = 0;",
        "Option::None",
    ]
    .iter()
    .filter(|s| !s.starts_with("let mut"))
    .map(|s| s.to_string())
    .collect();
    let shells = ["m = __V__;", "b = __V__;", "let a: Int = { m = __V__; 1 };"];
    run_multi("t5_assign_rhs", &vals, &shells, &["Int", "Bool"], &mut b);
    assert_empty("t5_assignment_rhs_context", b);
}
