//! Differential tests for `Result` exit diagnostics (`E1130`/`E1131`) and
//! template non-`T` parameter positions when `PlainBridge` declines to bridge
//! the surrounding expression (for example because a branch or subterm calls a
//! generic template). Transparent forwarders (parentheses, value blocks,
//! continuing `if`/`match` tails) must report at the outermost result-producing
//! start location (`Checker::result_outer_loc`), never at an inner leaf.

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
fn mix_g<T: Copy>(v: T, n: Int, b: Bool) -> T {
    let k = n;
    v
}
"#;

const PLAIN_DECLS: &str = r#"fn rget_g(x: Int) -> Result<Int, ParseError> {
    let keep = x;
    parse_res(true)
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

fn assert_matrix_parity(label: &str, cases: &[String]) {
    let mut bad = Vec::new();
    for body in cases {
        let plain_src = format!(
            "{COMMON}{PLAIN_DECLS}fn probe(t: Int, flag: Bool, n: Int, p: Point) -> Int {{\n{body}\n0\n}}\nfn main() {{}}\n"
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
fn unbridged_result_exit_locations_match_outermost_forwarder() {
    let exprs = [
        "rget_g(1)",
        "(rget_g(1))",
        "((rget_g(1)))",
        "{ rget_g(1) }",
        "{ (rget_g(1)) }",
        "if flag { rget_g(1) } else { rget_g(2) }",
        "(if flag { rget_g(1) } else { rget_g(2) })",
        "if flag { (rget_g(1)) } else { { rget_g(2) } }",
        "match Option::Some(1) { Option::Some(v) => { rget_g(v) }, Option::None => { rget_g(2) } }",
        "match Option::Some(1) { Option::Some(v) => { (rget_g(v)) }, Option::None => { rget_g(2) } }",
    ];
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a = (E);",
        "let a = { E };",
        "let a: Int = { E };",
        "let a = if flag { E } else { 1 };",
        "let a = if flag { 1 } else { E };",
        "let a = if flag { return 1; E } else { 2 };",
        "let a = match Option::Some(1) { Option::Some(v) => { E }, Option::None => { 2 } };",
        "t = E;",
        "if E { return 1; }",
        "while E { break; }",
        "return E;",
        "return (E);",
        "return { E };",
        "discard E;",
        "discard (E);",
        "discard ((E));",
        "discard { E };",
        "print(E);",
        "take_int(E);",
        "take_int((E));",
        "let a = take_int((E));",
        "let p = Point(x: E, y: 1);",
        "let p = Point(x: (E), y: 1);",
        "let a = E + 1;",
        "let a = 1 + E;",
        "let a = (E) + 1;",
        "let a = -E;",
        "let a = !E;",
        "let a = E == 1;",
        "let a = (E)?;",
        "let a = E?;",
        "match E { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        // Implicit discards: block statement, statement if/loop/match tails, unreachable tails.
        "{ E }",
        "{ { E } }",
        "{ (E) }",
        "{ ((E)) }",
        "{ { (E) } }",
        "if flag { E }",
        "if flag { E } else { u(); }",
        "if flag { (E) } else { (E) }",
        "while flag { E }",
        "loop { E break; }",
        "loop { break; E }",
        "if flag { return 1; E }",
        "if flag { loop { break; } E }",
        "match Option::Some(1) { Option::Some(v) => { E }, Option::None => {} }",
        "match Option::Some(1) { Option::Some(v) => { (E) }, Option::None => {} }",
        "match Option::Some(1) { Option::Some(v) => { return 1; E }, Option::None => {} }",
        "let x = 0; { E }",
        // Nested combinations of non-bridging wrappers.
        "let a = if flag { (if flag { { E } } else { 1 }) } else { 2 };",
        "if flag { { E } } else if flag { ((E)) } else { u(); }",
    ];
    let mut cases: Vec<String> = Vec::new();
    for e in exprs {
        for sh in shells {
            cases.push(sh.replace("E", e));
        }
    }
    assert_matrix_parity("outer_loc", &cases);
}

#[test]
fn partially_bridged_branch_tails_report_outer_position() {
    // Outer `if` cannot be bridged because one branch calls a template, but
    // the first branch tail `parse_res(true)` is itself plain-bridgeable.
    // `Checker` still reports `E1130`/`E1131` at the outer `if` or `(` start.
    let cases: Vec<String> = [
        "let a: Int = if flag { parse_res(true) } else { rget_g(1) };",
        "let a: Int = (if flag { parse_res(true) } else { rget_g(1) });",
        "let a: Int = ((if flag { (parse_res(true)) } else { rget_g(1) }));",
        "let a: Int = match Option::Some(1) { Option::Some(v) => { parse_res(true) }, Option::None => { rget_g(v) } };",
        "return if flag { parse_res(true) } else { rget_g(1) };",
        "discard if flag { parse_res(true) } else { rget_g(1) };",
        "if flag { parse_res(true) } else { rget_g(1) };",
        "{ if flag { parse_res(true) } else { rget_g(1) } }",
        "if flag { if flag { parse_res(true) } else { parse_res(false) } } else { rget_g(1) }",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_matrix_parity("partial_bridge", &cases);
}

#[test]
fn template_non_t_parameters_keep_plain_context_help() {
    let exprs = [
        "missing_n",
        "true",
        "u()",
        "(u())",
        "rget_g(1)",
        "(rget_g(1))",
        "{ rget_g(1) }",
        "if flag { rget_g(1) } else { rget_g(2) }",
    ];
    let shells = [
        "let a = mix_g(1, E, true);",
        "let a = mix_g(1, (E), true);",
        "let a = mix_g(1, 1, E);",
        "let a: Int = mix_g(1, E, true);",
        "let a = if flag { mix_g(1, E, true) } else { mix_g(2, E, false) };",
        "if mix_g(1, E, true) > 0 { return 1; }",
        "return mix_g(1, E, true);",
        "print(mix_g(1, E, true));",
    ];
    let mut cases = Vec::new();
    for e in exprs {
        for sh in shells {
            cases.push(sh.replace("E", e));
        }
    }
    assert_matrix_parity("non_t_param", &cases);
}

#[test]
fn symbolic_option_none_payload_shape_is_checked_at_definition() {
    // Container shape on `Option::None(1)` in a symbolic `T` position is an
    // intentional definition-site rule (`E1017`), matching
    // `precheck_bridge::symbolic_option_none_payload_shape_is_checked_at_definition`.
    let src = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T) -> Int {{\n    let a = mix_g(Option::None(1), 1, true);\n    0\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("Option::None(1) in T position must fail");
    assert_eq!(d.code, "E1017", "{d:?}");
}
