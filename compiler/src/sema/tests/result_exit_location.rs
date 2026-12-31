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
    for raw_body in cases {
        let body_owned = complete_int_body(raw_body);
        let body = body_owned.as_str();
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
    assert!(
        bad.is_empty(),
        "{} mismatches out of {}:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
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
        "let a = __VAL__;",
        "let a: Int = __VAL__;",
        "let a = (__VAL__);",
        "let a = { __VAL__ };",
        "let a: Int = { __VAL__ };",
        "let a = if flag { __VAL__ } else { 1 };",
        "let a = if flag { 1 } else { __VAL__ };",
        "let a = if flag { return 1; __VAL__ } else { 2 };",
        "let a = match Option::Some(1) { Option::Some(v) => { __VAL__ }, Option::None => { 2 } };",
        "t = __VAL__;",
        "if __VAL__ { return 1; }",
        "while __VAL__ { break; }",
        "return __VAL__;",
        "return (__VAL__);",
        "return { __VAL__ };",
        "discard __VAL__;",
        "discard (__VAL__);",
        "discard ((__VAL__));",
        "discard { __VAL__ };",
        "print(__VAL__);",
        "take_int(__VAL__);",
        "take_int((__VAL__));",
        "let a = take_int((__VAL__));",
        "let p = Point(x: __VAL__, y: 1);",
        "let p = Point(x: (__VAL__), y: 1);",
        "let a = __VAL__ + 1;",
        "let a = 1 + __VAL__;",
        "let a = (__VAL__) + 1;",
        "let a = -__VAL__;",
        "let a = !__VAL__;",
        "let a = __VAL__ == 1;",
        "let a = (__VAL__)?;",
        "let a = __VAL__?;",
        "match __VAL__ { Result::Ok(v) => { print(v); }, Result::Err(e) => { print(0); } }",
        // Implicit discards: block statement, statement if/loop/match tails, unreachable tails.
        "{ __VAL__ }",
        "{ { __VAL__ } }",
        "{ (__VAL__) }",
        "{ ((__VAL__)) }",
        "{ { (__VAL__) } }",
        "if flag { __VAL__ }",
        "if flag { __VAL__ } else { u(); }",
        "if flag { (__VAL__) } else { (__VAL__) }",
        "while flag { __VAL__ }",
        "loop { let _lv = __VAL__; break; }",
        "loop { break; }",
        "if flag { return 1; __VAL__ }",
        "if flag { loop { break; } __VAL__ }",
        "match Option::Some(1) { Option::Some(v) => { __VAL__ }, Option::None => {} }",
        "match Option::Some(1) { Option::Some(v) => { (__VAL__) }, Option::None => {} }",
        "match Option::Some(1) { Option::Some(v) => { return 1; __VAL__ }, Option::None => {} }",
        "let x = 0; { __VAL__ }",
        // Nested combinations of non-bridging wrappers.
        "let a = if flag { (if flag { { __VAL__ } } else { 1 }) } else { 2 };",
        "if flag { { __VAL__ } } else if flag { ((__VAL__)) } else { u(); }",
    ];
    let mut cases: Vec<String> = Vec::new();
    for e in exprs {
        for sh in shells {
            cases.push(sh.replace("__VAL__", e));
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
        "if flag { parse_res(true) } else { rget_g(1) }",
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
        "let a = mix_g(1, __VAL__, true);",
        "let a = mix_g(1, (__VAL__), true);",
        "let a = mix_g(1, 1, __VAL__);",
        "let a: Int = mix_g(1, __VAL__, true);",
        "let a = if flag { mix_g(1, __VAL__, true) } else { mix_g(2, __VAL__, false) };",
        "if mix_g(1, __VAL__, true) > 0 { return 1; }",
        "return mix_g(1, __VAL__, true);",
        "print(mix_g(1, __VAL__, true));",
    ];
    let mut cases = Vec::new();
    for e in exprs {
        for sh in shells {
            cases.push(sh.replace("__VAL__", e));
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
