//! Differential and regression tests for annotated `let` initializer
//! type-mismatch help (`let name: T = expr;`) in template precheck when the
//! initializer cannot be delegated to `PlainBridge` (for example it calls a
//! generic template).
//!
//! Ordinary `Checker::expected_let_init` calls `let_init_use_mismatch` to
//! choose help based on how the binding is read or assigned later in the
//! function; unbridged template precheck now shares that helper and keeps
//! symbolic `T` bindings opaque (`None` type in `VisibleScope`, placeholder
//! return hint omitted) so `T` layouts never leak as `Int`.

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
fn take_bool(b: Bool) -> Bool { b }
fn take_int(x: Int) -> Int { x }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc<T: Copy>(x: T) -> Color { let k = x; Color::Red }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc(x: Int) -> Color { let k = x; Color::Red }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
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

#[test]
fn let_init_use_mismatch_unbridged_matrix_matches_plain() {
    let inits = [
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "gc(1)",
        "go(1)",
        "gr(1)",
        "(gb(1))",
        "(gi(1))",
        "if flag { gb(1) } else { false }",
        "if flag { gi(1) } else { 2 }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); 1 }",
        "gb(1) == true",
        "gi(1) + 1",
    ];
    let typs = ["Int", "Bool", "Point", "Option<Int>"];
    let uses = [
        "",
        "\nif a { print(1); }",
        "\nlet z = a + 1;",
        "\nlet z = take_int(a);",
        "\nlet z = take_bool(a);",
        "\nif a { print(1); }\nlet z = a + 1;",
        "\na = true;",
        "\na = 2;",
        "\na = true;\na = 2;",
        "\n{ let a = false; if a {} }\nif a { print(1); }",
        "\n{ let a = 5; let q = a + 1; }\nif a { print(1); }",
    ];
    let mut cases = Vec::new();
    for init in inits {
        for ty in typs {
            for u in uses {
                let mut_kw = if u.contains("a =") { "mut " } else { "" };
                cases.push(format!("let {mut_kw}a: {ty} = {init};{u}\nreturn 0;"));
            }
        }
    }
    let mut bad = Vec::new();
    for body in &cases {
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> Int {{\n{body}\n}}\nfn main() {{}}\n"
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
                "{body}\n  P: {}\n  G: {}",
                fmt_diag(&plain_src, dp.as_ref()),
                fmt_diag(&gen_src, dg.as_ref())
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} let-init mismatches out of {}:\n{}",
        bad.len(),
        cases.len(),
        bad.iter().take(30).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn symbolic_t_reads_do_not_force_placeholder_int_hint() {
    // `t` is a `T` parameter; later `let z = a + t;` would treat `t` as `Int`
    // if the precheck leaked placeholder layouts into `VisibleScope`.
    // With `a: Int` and `t: T` the `+` fails on its own or reports without
    // pretending `t` is `Int`; verify `let a: Int = gb(1); let z = a + 1;`
    // still names the real `Int` use and not `T`.
    let src = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    let a: Int = gb(1);\n    let z = a + 1;\n    z\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("Int binding initialized with Bool must fail");
    assert_eq!(d.code, "E1101");
    assert!(d.help.contains("an `Int` is required"), "help={}", d.help);
}
