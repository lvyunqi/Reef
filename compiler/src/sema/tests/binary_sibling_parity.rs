//! Differential tests for binary operators when the surrounding expression
//! cannot be delegated to `PlainBridge` (because one operand calls a generic
//! template or is a branch mixing symbolic values). Sibling operand help
//! (`name_wrong_sibling`), comparison peer contexts and enclosing position
//! steps must match `Checker::check_binary` verbatim.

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

fn check_cases(label: &str, cases: &[String]) {
    let mut bad = Vec::new();
    for body in cases {
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n0\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n0\n}}\nfn main() {{}}\n"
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
    assert!(
        bad.is_empty(),
        "{} mismatches out of {}:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
}

#[test]
fn nonbridged_binary_operand_errors_and_sibling_help_match_plain() {
    // Note: `gb` takes `x: T` in generic and `x: Int` in plain -> keep `gb` argument
    // `1` (Int) so `gb(1)` infers T=Int on generic side and compiles cleanly on plain side.
    let bad_lefts = [
        "missing_l",
        "true",
        "p",
        "u()",
        "print(1)",
        "parse_res(true)",
        "Option::Some(1)",
        "-missing_u",
        "!missing_u2",
        "if flag { true } else { 1 }",
        "{ true }",
        "gr(1)",
        "(gr(1))",
    ];
    let siblings = ["gb(1)", "gi(1)"];
    let ops = [
        "+", "-", "*", "/", "%", "<", "<=", ">", ">=", "&&", "||", "==", "!=",
    ];
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a: Bool = E;",
        "if E { return 1; }",
        "return E;",
        "discard E;",
        "print(E);",
        "let a = (E);",
        "let a = 1 + E;",
        "let a = E + 1;",
    ];
    let mut cases = Vec::new();
    for sib in siblings {
        for l in bad_lefts {
            for op in ops {
                // Also reverse left/sibling order to exercise rhs failure with sibling lht.
                for expr in [
                    format!("{l} {op} {sib}"),
                    format!("{sib} {op} {l}"),
                    format!("({l}) {op} {sib}"),
                ] {
                    for sh in shells {
                        cases.push(sh.replace("E", &expr));
                    }
                }
            }
        }
    }
    check_cases("bin_sibling", &cases);
}
