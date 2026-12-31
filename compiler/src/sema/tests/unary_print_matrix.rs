//! Differential matrix for unary operators and `print` expressions when the
//! surrounding expression is not delegated to `PlainBridge` (because an
//! operand calls a generic template or mixes symbolic and concrete nodes).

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
fn one() -> Int { 1 }
fn flag_fn() -> Bool { true }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int {
    let k = x;
    1
}
fn gb<T: Copy>(x: T) -> Bool {
    let k = x;
    true
}
fn gu<T: Copy>(x: T) {
    let k = x;
}
fn gp<T: Copy>(x: T) -> Point {
    let k = x;
    Point(x: 1, y: 2)
}
fn gc<T: Copy>(x: T) -> Color {
    let k = x;
    Color::Red
}
fn go<T: Copy>(x: T) -> Option<Int> {
    let k = x;
    Option::Some(1)
}
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> {
    let k = x;
    parse_res(true)
}
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int {
    let k = x;
    1
}
fn gb(x: Int) -> Bool {
    let k = x;
    true
}
fn gu(x: Int) {
    let k = x;
}
fn gp(x: Int) -> Point {
    let k = x;
    Point(x: 1, y: 2)
}
fn gc(x: Int) -> Color {
    let k = x;
    Color::Red
}
fn go(x: Int) -> Option<Int> {
    let k = x;
    Option::Some(1)
}
fn gr(x: Int) -> Result<Int, ParseError> {
    let k = x;
    parse_res(true)
}
"#;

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

fn run_matrix(label: &str, cases: &[String]) -> Vec<String> {
    let mut bad = Vec::new();
    for raw_body in cases {
        let body_owned = complete_int_body(raw_body);
        let body = body_owned.as_str();
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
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
fn unary_and_print_unbridged_matrix() {
    // Unaries combining non-bridging template calls with wrong operand types or missing names:
    let unary_cases_inner = [
        "-gi(1)",
        "-gb(1)",
        "-gu(1)",
        "-gp(1)",
        "-gc(1)",
        "-go(1)",
        "-gr(1)",
        "-(gi(1))",
        "-(-gi(1))",
        "-!gb(1)",
        "!gb(1)",
        "!gi(1)",
        "!gu(1)",
        "!gp(1)",
        "!gr(1)",
        "!(-gi(1))",
        "-(1 + true)",
        "!(1 == true)",
        // Non-template operand errors inside unaries that sit in a non-bridging parent:
        "-missing_u",
        "!missing_b",
        "-u()",
        "!u()",
        "-(true)",
        "!(false)",
    ];
    let unary_shells = [
        "let a = __VAL__;",
        "let a: Int = __VAL__;",
        "let a: Bool = __VAL__;",
        "if __VAL__ { return 1; }",
        "while __VAL__ { break; }",
        "return __VAL__;",
        "discard __VAL__;",
        "print(__VAL__);",
        "let a = (__VAL__);",
        "let a = -__VAL__;",
        "let a = !__VAL__;",
        "let a = __VAL__ + 1;",
        "let a = __VAL__ == 1;",
        "let a = __VAL__ == true;",
        "let a = __VAL__ && true;",
        "let a = { __VAL__ };",
        "let a = if flag { __VAL__ } else { gi(1) };",
        "let a = if flag { gi(1) } else { __VAL__ };",
        "{ __VAL__ }",
        "if flag { __VAL__ }",
        "if flag { return 1; __VAL__ }",
        "__VAL__",
    ];
    let mut unary_cases = Vec::new();
    for inner in unary_cases_inner {
        for sh in unary_shells {
            unary_cases.push(sh.replace("__VAL__", inner));
        }
    }
    let bad_unary = run_matrix("unary", &unary_cases);

    // Print matrix: include non-bridging template call args (gu(1) unit, gp(1) record, gc(1) variant,
    // go(1) Option, gr(1) Result, gi(1) Int, gb(1) Bool) and nested/parenthesised print combos.
    let print_args = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gp(1)",
        "gc(1)",
        "go(1)",
        "gr(1)",
        "(gu(1))",
        "(gr(1))",
        "(gp(1))",
        "print(1)",
        "(print(1))",
        "print(print(1))",
        "print((print(1)))",
        "print(gi(1))",
        "(print(gi(1)))",
        "missing_p",
        "true",
        "u()",
        "parse_res(true)",
        "1 + true",
        "if flag { gi(1) } else { 2 }",
        "{ gi(1) }",
        "if flag { gu(1) } else { u() }",
        "\"lit\"",
        "(\"lit\")",
    ];
    let mut print_exprs: Vec<String> = Vec::new();
    for a in print_args {
        print_exprs.push(format!("print({a})"));
        print_exprs.push(format!("print({a}, 1)"));
        print_exprs.push(format!("print(1, {a})"));
        print_exprs.push(format!("print(({a}))"));
        // Multi-arg with a non-bridging second arg to block bridge even when first arg is plain:
        print_exprs.push(format!("print(missing_first, {a})"));
        print_exprs.push(format!("print({a}, missing_second)"));
        print_exprs.push(format!("print({a}, gu(1))"));
        print_exprs.push(format!("print({a}, gr(1))"));
        print_exprs.push(format!("print({a}, true)"));
        print_exprs.push(format!("print({a}, 1 + true)"));
    }
    let mut print_cases = Vec::new();
    for pe in &print_exprs {
        for sh in [
            "let _u = __VAL__;",
            "{ let _u = __VAL__; }",
            "{ __VAL__ }",
            "if flag { let _u = __VAL__; }",
            "if flag { __VAL__ }",
            "while flag { let _u = __VAL__; }",
            "loop { let _lp = __VAL__; break; }",
            "loop { let _lp = __VAL__; break; }",
            "discard __VAL__;",
            "let a = __VAL__;",
            "let a: Int = __VAL__;",
            "let a = (__VAL__);",
            "let a = (__VAL__);",
            "if __VAL__ { return 1; }",
            "while __VAL__ { break; }",
            "return __VAL__;",
            "let a = take_int(__VAL__);",
        ] {
            if sh.is_empty() {
                continue;
            }
            print_cases.push(sh.replace("__VAL__", pe));
        }
    }
    let bad_print = run_matrix("print", &print_cases);

    assert!(
        bad_unary.is_empty() && bad_print.is_empty(),
        "unary mismatches ({}/{}), print mismatches ({}/{}):\n=== UNARY ===\n{}\n=== PRINT ===\n{}",
        bad_unary.len(),
        unary_cases.len(),
        bad_print.len(),
        print_cases.len(),
        bad_unary.join("\n"),
        bad_print.join("\n")
    );
}
