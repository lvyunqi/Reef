//! Temporary probe for return/tail and symbolic-parameter inner checks.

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
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn id_g<T: Copy>(v: T) -> T { v }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn id_g(v: Int) -> Int { v }
"#;

fn fmt_diag(src: &str, d: &Diagnostic) -> String {
    format!(
        "{} L{}:{} | {}\n     reason: {}\n     help: {}\n     repairs: {:?}",
        d.code,
        d.location.line,
        d.location.column,
        d.message,
        d.reason,
        d.help,
        repair_texts(src, d)
    )
}

fn compare_sources(label: &str, pairs: &[(String, String)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (p, g) in pairs {
        let dp = check_m2(p).err();
        let dg = check_m2(g).err();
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
                    && repair_texts(p, x) == repair_texts(g, y)
            }
            _ => false,
        };
        if !matched {
            bad.push(format!(
                "{label} | body P:\n{g}\n  P: {}\n  G: {}",
                dp.as_ref().map_or("OK".to_string(), |d| fmt_diag(p, d)),
                dg.as_ref().map_or("OK".to_string(), |d| fmt_diag(g, d))
            ));
        }
    }
    bad
}

fn mk_pair(sig_plain: &str, sig_gen: &str, body: &str) -> (String, String) {
    (
        format!("{COMMON}{PLAIN_DECLS}{sig_plain} {{\n{body}\n}}\nfn main() {{}}\n"),
        format!("{COMMON}{GEN_DECLS}{sig_gen} {{\n{body}\n}}\nfn main() {{}}\n"),
    )
}

#[test]
fn probe_return_and_tail_nonbridged() {
    // Non-T slot expressions that block PlainBridge by calling a template or mixing a template call inside a branch.
    let exprs = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gp(1)",
        "gr(1)",
        "print(gi(1))",
        "(print(gi(1)))",
        "if flag { gi(1) } else { gb(1) }",
        "if flag { gb(1) } else { gi(1) }",
        "if flag { gi(1) } else { 2 }",
        "if flag { true } else { gb(1) }",
        "if flag { gu(1) } else { u() }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); gu(1) }",
        "{ return gb(1); }",
        "{ return gu(1); }",
        "{ return gi(1); }",
        "gi(1) + 1",
        "gb(1) + 1",
        "gb(1) == true",
        "gi(1) == true",
        "gb(1) && false",
        "!gb(1)",
        "-gb(1)",
        "gr(1)?",
        "gi(1)?",
    ];
    let mut bad_all = String::new();
    for (ret, tail_fallback) in [
        ("Int", "0"),
        ("Bool", "false"),
        ("Point", "Point(x: 1, y: 2)"),
        ("", ""),
        ("Result<Int, ParseError>", "parse_res(true)"),
    ] {
        for e in exprs {
            for is_ret in [true, false] {
                let body = if is_ret {
                    format!("return {e};\n{tail_fallback}")
                } else {
                    e.to_string()
                };
                let (p, g) = mk_pair(
                    &format!("fn probe(flag: Bool) -> {ret}"),
                    &format!("fn probe<T: Copy>(t: T, flag: Bool) -> {ret}"),
                    &body,
                );
                let bad = compare_sources("ret_tail", &[(p, g)]);
                for b in bad {
                    bad_all.push_str(&b);
                    bad_all.push('\n');
                }
            }
        }
    }
    assert!(bad_all.is_empty(), "return/tail mismatches:\n{bad_all}");
}

#[test]
fn probe_symbolic_param_inner_errors() {
    // Expressions placed inside a T-typed slot (id_g(arg)) or returned from a -> T function.
    // Inner concrete errors must match a plain function with a generic Int slot in the same outer context.
    // For plain comparison, id_p takes Bool and returns Bool, probe_plain has param t: Bool so `t` inside arg
    // has the same role of a non-Int opaque local? No: for inner concrete errors NOT involving t we omit t.
    let inners = [
        "gu(1)",
        "gb(1)",
        "gp(1)",
        "gi(1)",
        "print(1)",
        "(print(1))",
        "missing_s",
        "t.x",
        "t + 1",
        "t ?",
        "1 + t",
        "Option::None(1)",
        "Option::Some(gu(1))",
        "Result::Ok(1)",
        "Point(x: gu(1), y: 1)",
        "if flag { gu(1) } else { u() }",
        "{ return 1; }",
        "if flag { print(1) } else { print(2) }",
        "!gu(1)",
        "-gu(1)",
    ];
    let mut pairs = Vec::new();
    for inner in inners {
        for form in [
            format!("let a = id_g({inner});"),
            format!("let a = id_g(({inner}));"),
            format!("let a: T_PLACEHOLDER = ({inner});"),
        ] {
            let body_g = if form.contains("T_PLACEHOLDER") {
                form.replace("T_PLACEHOLDER", "T")
            } else {
                form.clone()
            };
            let body_p = if form.contains("T_PLACEHOLDER") {
                form.replace("T_PLACEHOLDER", "Bool")
            } else {
                form.clone()
            };
            let (p, g) = mk_pair(
                "fn probe(flag: Bool) -> Bool",
                "fn probe<T: Copy>(t: T, flag: Bool) -> T",
                &format!("{body_g}\n{{ let unused_tail = 1; }}\n")
                    .replace("\n{ let unused_tail = 1; }", "\nreturn t;"),
            );
            let (_, g_full) = mk_pair(
                "fn probe(flag: Bool) -> Bool",
                "fn probe<T: Copy>(t: T, flag: Bool) -> T",
                &format!("{body_g}\nreturn t;"),
            );
            let (p_full, _) = mk_pair(
                "fn probe(flag: Bool) -> Bool",
                "fn probe<T: Copy>(t: T, flag: Bool) -> T",
                &format!("{body_p}\nreturn t;"),
            );
            pairs.push((p_full, g_full));
            let _ = p;
            let _ = g;
        }
    }
    let bad = compare_sources("sym_param", &pairs);
    assert!(
        bad.is_empty(),
        "symbolic param mismatches ({}):\n{}",
        bad.len(),
        bad.iter().take(25).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn probe_cond_nonbridged_types() {
    // Condition expressions with non-bridging template calls and concrete non-Bool result types:
    let conds = [
        "if flag { gi(1) } else { 2 }",
        "if flag { 1 } else { gi(1) }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); Point(x: 1, y: 2) }",
        "match gb(1) { true => gi(1), false => 2 }",
        "if flag { Point(x: gi(1), y: 1) } else { Point(x: 1, y: 2) }",
        "(if flag { gi(1) } else { 2 })",
        "((if flag { gi(1) } else { 2 }))",
    ];
    let mut pairs = Vec::new();
    for c in conds {
        for kw in ["if", "while"] {
            let body = if kw == "if" {
                format!("if {c} {{ print(1); }}\nreturn 0;")
            } else {
                format!("while {c} {{ break; }}\nreturn 0;")
            };
            pairs.push(mk_pair(
                "fn probe(flag: Bool) -> Int",
                "fn probe<T: Copy>(t: T, flag: Bool) -> Int",
                &body,
            ));
        }
    }
    let bad = compare_sources("cond", &pairs);
    assert!(bad.is_empty(), "cond mismatches:\n{}", bad.join("\n"));
}
