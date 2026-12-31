//! Temporary probe for SymbolicParam soundness and inner error precedence (PR #636).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("probe failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("probe failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRELUDE: &str = r#"variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn one() -> Int { 1 }
fn truth() -> Bool { true }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn opt_int_local() -> Option<Int> { Option::Some(3) }
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn id_t<U: Copy>(x: U) -> U { x }
fn opt_t<U: Copy>(x: Option<U>) -> Option<U> { x }
"#;

fn fmt_d(r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{} L{}:{} | {} | {}",
            d.code, d.location.line, d.location.column, d.message, d.help
        ),
    }
}

#[test]
fn probe_a_legal_concrete_in_symbolic_positions_never_rejected() {
    let int_exprs = [
        "1",
        "one()",
        "gi(1)",
        "(gi(1))",
        "if flag { 1 } else { 2 }",
        "if flag { one() } else { gi(2) }",
        "{ let k = gi(1); k }",
        "{ let k = gi(1); 1 }",
        "match opt_int_local() { Option::None => { 1 }, Option::Some(v) => { v } }",
        "parse_res(flag)?",
        "(parse_res(flag))?",
        "1 + 2",
        "{ { 7 } }",
        "({ 8 })",
    ];
    let bool_exprs = [
        "true",
        "false",
        "gb(1)",
        "!false",
        "1 < 2",
        "1 == 2",
        "true && false",
        "if flag { true } else { false }",
        "{ let k = gb(1); k }",
        "(true)",
    ];
    let pre = PRELUDE;
    let mut failures = Vec::new();

    for (val_name, vals, alt) in [
        ("Int", &int_exprs[..], "0"),
        ("Bool", &bool_exprs[..], "false"),
    ] {
        for e in vals {
            let shapes = [
                (
                    "ret_T",
                    format!("fn probe(flag: Bool) -> {val_name}"),
                    format!("return {e};"),
                    "fn probe<T: Copy>(flag: Bool) -> T".to_string(),
                    format!("return {e};"),
                ),
                (
                    "tail_T",
                    format!("fn probe(flag: Bool) -> {val_name}"),
                    e.to_string(),
                    "fn probe<T: Copy>(flag: Bool) -> T".to_string(),
                    e.to_string(),
                ),
                (
                    "let_T",
                    format!("fn probe(flag: Bool) -> {val_name}"),
                    format!("let v: {val_name} = {e};\nreturn v;"),
                    "fn probe<T: Copy>(flag: Bool) -> T".to_string(),
                    format!("let v: T = {e};\nreturn v;"),
                ),
                (
                    "opt_some_tail",
                    format!("fn probe(flag: Bool) -> Option<{val_name}>"),
                    format!("Option::Some({e})"),
                    "fn probe<T: Copy>(flag: Bool) -> Option<T>".to_string(),
                    format!("Option::Some({e})"),
                ),
                (
                    "opt_some_let",
                    "fn probe(flag: Bool)".to_string(),
                    format!("let w: Option<{val_name}> = Option::Some({e});\nprint(1);"),
                    "fn probe<T: Copy>(flag: Bool)".to_string(),
                    format!("let w: Option<T> = Option::Some({e});\nprint(1);"),
                ),
                (
                    "block_in_T",
                    format!("fn probe(flag: Bool) -> {val_name}"),
                    format!("return {{ let k = 1; {e} }};"),
                    "fn probe<T: Copy>(flag: Bool) -> T".to_string(),
                    format!("return {{ let k = 1; {e} }};"),
                ),
                (
                    "if_in_T",
                    format!("fn probe(flag: Bool) -> {val_name}"),
                    format!("return if flag {{ {e} }} else {{ {alt} }};"),
                    "fn probe<T: Copy>(flag: Bool) -> T".to_string(),
                    format!("return if flag {{ {e} }} else {{ {alt} }};"),
                ),
            ];
            for (label, p_sig, p_body, g_sig, g_body) in shapes {
                let p_src = format!("{pre}{p_sig} {{\n{p_body}\n}}\nfn main() {{}}\n");
                let g_src = format!("{pre}{GEN_DECLS}{g_sig} {{\n{g_body}\n}}\nfn main() {{}}\n");
                let rp = check_m2(&p_src);
                let rg = check_m2(&g_src);
                if rp.is_err() || rg.is_err() {
                    failures.push(format!(
                        "{label}/{val_name} E={e}\n  P: {}\n  G: {}",
                        fmt_d(&rp),
                        fmt_d(&rg)
                    ));
                }
            }

            let plain_callee = if val_name == "Int" {
                "id_int"
            } else {
                "id_bool"
            };
            let p_src = format!(
                "{pre}fn id_int(x: Int) -> Int {{ x }}\nfn id_bool(x: Bool) -> Bool {{ x }}\nfn probe(flag: Bool) -> {val_name} {{\nlet v = {plain_callee}({e});\nreturn v;\n}}\nfn main() {{}}\n"
            );
            let g_src = format!(
                "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v = id_t({e});\nreturn v;\n}}\nfn main() {{}}\n"
            );
            let rp = check_m2(&p_src);
            let rg = check_m2(&g_src);
            if rp.is_err() || rg.is_err() {
                failures.push(format!(
                    "call_T/{val_name} E={e}\n  P: {}\n  G: {}",
                    fmt_d(&rp),
                    fmt_d(&rg)
                ));
            }

            let p_src = format!(
                "{pre}fn id_opt(x: Option<{val_name}>) -> Option<{val_name}> {{ x }}\nfn probe(flag: Bool) {{\nlet w = id_opt(Option::Some({e}));\n}}\nfn main() {{}}\n"
            );
            let g_src = format!(
                "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) {{\nlet w = opt_t(Option::Some({e}));\n}}\nfn main() {{}}\n"
            );
            let rp = check_m2(&p_src);
            let rg = check_m2(&g_src);
            if rp.is_err() || rg.is_err() {
                failures.push(format!(
                    "opt_t_unit/{val_name} E={e}\n  P: {}\n  G: {}",
                    fmt_d(&rp),
                    fmt_d(&rg)
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} legal soundness failures:\n{}",
        failures.len(),
        failures
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn probe_b_inner_concrete_errors_in_symbolic_positions() {
    let bad_exprs = [
        "missing_var_xyz",
        "missing_fn_xyz(1)",
        "u(1)",
        "take_bool(1)",
        "1 + true",
        "1 == true",
        "gi(1)?",
        "u().x",
        "gu(1).x",
        "PointMissing(x: 1)",
        "if 1 { 1 } else { 2 }",
        "if flag { 1 }",
        "Option::None",
        "gu(1)",
        "(gu(1))",
        "print(1)",
    ];
    type Bk = (String, usize, Vec<String>);
    let mut buckets: Vec<Bk> = Vec::new();
    for e in bad_exprs {
        let cases = [
            (
                "ret_T",
                "fn probe(flag: Bool) -> Int",
                format!("return {e};"),
                "fn probe<T: Copy>(flag: Bool) -> T",
                format!("return {e};"),
            ),
            (
                "tail_T",
                "fn probe(flag: Bool) -> Int",
                e.to_string(),
                "fn probe<T: Copy>(flag: Bool) -> T",
                e.to_string(),
            ),
            (
                "opt_tail_Some",
                "fn probe(flag: Bool) -> Option<Int>",
                format!("Option::Some({e})"),
                "fn probe<T: Copy>(flag: Bool) -> Option<T>",
                format!("Option::Some({e})"),
            ),
            (
                "opt_let_Some",
                "fn probe(flag: Bool)",
                format!("let a: Option<Int> = Option::Some({e});"),
                "fn probe<T: Copy>(flag: Bool)",
                format!("let a: Option<T> = Option::Some({e});"),
            ),
            (
                "call_T_arg",
                "fn probe(flag: Bool)",
                format!("let a = id_t({e});\nprint(1);"),
                "fn probe<T: Copy>(flag: Bool)",
                format!("let a = id_t({e});\nprint(1);"),
            ),
        ];
        for (label, p_sig, pb, g_sig, gb) in cases {
            let psrc = format!("{PRELUDE}{GEN_DECLS}{p_sig} {{\n{pb}\n}}\nfn main() {{}}\n");
            let gsrc = format!("{PRELUDE}{GEN_DECLS}{g_sig} {{\n{gb}\n}}\nfn main() {{}}\n");
            let rp = check_m2(&psrc);
            let rg = check_m2(&gsrc);
            let key = match (&rp, &rg) {
                (Ok(()), Ok(())) => format!("{label}: BOTH_OK"),
                (Ok(()), Err(y)) => format!("{label}: P_OK vs G_{}", y.code),
                (Err(x), Ok(())) => format!("{label}: P_{} vs G_OK", x.code),
                (Err(x), Err(y)) => {
                    if x.code == y.code
                        && x.location.line == y.location.line
                        && x.location.column == y.location.column
                    {
                        if x.message == y.message && x.help == y.help {
                            continue;
                        }
                        format!("{label}: SAME_CODE_POS_{}_DIFF_TEXT", x.code)
                    } else {
                        format!(
                            "{label}: P_{}@{}:{} vs G_{}@{}:{}",
                            x.code,
                            x.location.line,
                            x.location.column,
                            y.code,
                            y.location.line,
                            y.location.column
                        )
                    }
                }
            };
            let entry = format!("{label} E = {e}\n  P: {}\n  G: {}", fmt_d(&rp), fmt_d(&rg));
            if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
                b.1 += 1;
                if b.2.len() < 3 {
                    b.2.push(entry);
                }
            } else {
                buckets.push((key, 1, vec![entry]));
            }
        }
    }
    if buckets.is_empty() {
        return;
    }
    let mut out = String::new();
    for (k, cnt, items) in buckets {
        out.push_str(&format!("BUCKET {k} count={cnt}\n"));
        for it in items {
            out.push_str(&it);
            out.push('\n');
        }
    }
    assert!(
        out.is_empty(),
        "{}",
        out.chars().take(28000).collect::<String>()
    );
}
