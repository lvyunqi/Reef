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
fn id_i(x: Int) -> Int { x }
fn id_b(x: Bool) -> Bool { x }
fn take_oi(x: Option<Int>) -> Int { 1 }
fn take_ob(x: Option<Bool>) -> Bool { true }
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn id_t<U: Copy>(x: U) -> U { x }
fn opt_t<U: Copy>(x: Option<U>) -> Option<U> { x }
fn wrap_t<U: Copy>(x: Option<U>) -> U { x }
"#;

fn fmt_d(_src: &str, r: &Result<(), Diagnostic>) -> String {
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
    let pre = format!("{PRELUDE}fn opt_int_local() -> Option<Int> {{ Option::Some(3) }}\n");
    let mut failures = Vec::new();

    let mut check = |label: &str, p_src: &str, g_src: &str| {
        let rp = check_m2(p_src);
        let rg = check_m2(g_src);
        if rp.is_err() || rg.is_err() {
            failures.push(format!(
                "{label}\n  P: {}\n  G: {}",
                fmt_d(p_src, &rp),
                fmt_d(g_src, &rg)
            ));
        }
    };

    for (val_name, vals, alt) in [
        ("Int", &int_exprs[..], "0"),
        ("Bool", &bool_exprs[..], "false"),
    ] {
        for e in vals {
            check(
                &format!("ret_T/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) -> {val_name} {{\nreturn {e};\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nreturn {e};\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("tail_T/{val_name} E={e}"),
                &format!("{pre}fn probe(flag: Bool) -> {val_name} {{\n{e}\n}}\nfn main() {{}}\n"),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\n{e}\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("let_T/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) -> {val_name} {{\nlet v: {val_name} = {e};\nreturn v;\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v: T = {e};\nreturn v;\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("call_T/{val_name} E={e}"),
                &format!(
                    "{pre}fn id_same(x: {val_name}) -> {val_name} {{ x }}\nfn probe(flag: Bool) -> {val_name} {{\nlet v = id_same({e});\nreturn v;\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v = id_t({e});\nreturn v;\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("opt_some_tail/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) -> Option<{val_name}> {{\nOption::Some({e})\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> Option<T> {{\nOption::Some({e})\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("opt_some_let/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) {{\nlet w: Option<{val_name}> = Option::Some({e});\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) {{\nlet w: Option<T> = Option::Some({e});\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("block_in_T/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) -> {val_name} {{\nreturn {{ let k = 1; {e} }};\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nreturn {{ let k = 1; {e} }};\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("if_in_T/{val_name} E={e}"),
                &format!(
                    "{pre}fn probe(flag: Bool) -> {val_name} {{\nreturn if flag {{ {e} }} else {{ {alt} }};\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nreturn if flag {{ {e} }} else {{ {alt} }};\n}}\nfn main() {{}}\n"
                ),
            );
            let opt_callee = if val_name == "Int" {
                "take_oi"
            } else {
                "take_ob"
            };
            check(
                &format!("opt_arg_call/{val_name} E={e}"),
                &format!("{pre}fn id_opt(x: Option<{val_name}>) -> Option<{val_name}> {{ x }}\nfn probe(flag: Bool) -> {val_name} {{\n{opt_callee}(0);\n0\n}}\nfn main() {{}}\n".replace("{opt_callee}(0);\n0", &format!("let w = id_opt(Option::Some({e}));\nlet z = 1;\nlet _ = z;\nreturn 1;"))),
                &format!("{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) {{\nlet w = opt_t(Option::Some({e}));\n}}\nfn main() {{}}\n"),
            );
        }
    }
    for (val_name, vals) in [("Int", &int_exprs[..]), ("Bool", &bool_exprs[..])] {
        let scalar = if val_name == "Int" { "0" } else { "false" };
        for e in vals {
            check(
                &format!("opt_t_call_arg/{val_name} E={e}"),
                &format!(
                    "{pre}fn id_opt(x: Option<{val_name}>) -> Option<{val_name}> {{ x }}\nfn probe(flag: Bool) -> {val_name} {{\nlet w = id_opt(Option::Some({e}));\nreturn {scalar};\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet w = opt_t(Option::Some({e}));\nreturn {e};\n}}\nfn main() {{}}\n"
                ),
            );
            check(
                &format!("opt_t_unit_call/{val_name} E={e}"),
                &format!(
                    "{pre}fn id_opt(x: Option<{val_name}>) -> Option<{val_name}> {{ x }}\nfn probe(flag: Bool) {{\nlet w = id_opt(Option::Some({e}));\n}}\nfn main() {{}}\n"
                ),
                &format!(
                    "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) {{\nlet w = opt_t(Option::Some({e}));\n}}\nfn main() {{}}\n"
                ),
            );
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
    // Errors inside E that are 100% concrete and independent of T.
    let bad_exprs = [
        "missing_var_xyz",       // E1001
        "missing_fn_xyz(1)",     // E1002
        "u(1)",                  // E1103 wrong arg count
        "take_bool(1)",          // E1101 inner param mismatch
        "1 + true",              // E1104
        "1 == true",             // E1104
        "gi(1)?",  // E1132 ? on Int (returns Int, enclosing T or Option<T> not Result)
        "u().x",   // E1119 field on unit
        "gu(1).x", // E1119 field on template unit call
        "PointMissing(x: 1)", // E1002 unknown record
        "if 1 { 1 } else { 2 }", // E1102 non-bool condition
        "if flag { 1 }", // E1113 missing else (in value pos)
        "Option::None", // E1021 untyped None (in T position)
    ];
    let pre = format!("{PRELUDE}fn opt_int_local() -> Option<Int> {{ Option::Some(3) }}\n");

    type Bk = (String, usize, Vec<String>);
    let mut buckets: Vec<Bk> = Vec::new();
    for e in bad_exprs {
        let cases = [
            (
                "ret_T",
                "-> T",
                format!("return {e};"),
                "-> Int",
                format!("return {e};"),
            ),
            ("tail_T", "-> T", e.to_string(), "-> Int", e.to_string()),
            (
                "opt_ret_Some",
                "Option<T>",
                format!("Option::Some({e})"),
                "Option<Int>",
                format!("Option::Some({e})"),
            ),
            (
                "opt_ret_tail_Some",
                "Option<T>",
                format!("return Option::Some({e});"),
                "Option<Int>",
                format!("return Option::Some({e});"),
            ),
            (
                "opt_let_Some",
                "unit",
                format!("let a: Option<T> = Option::Some({e});\n    return;"),
                "unit",
                format!("let a: Option<Int> = Option::Some({e});\n    return;"),
            ),
        ];
        for (label, g_rt, gb, p_rt, pb) in cases {
            let g_sig = match g_rt {
                "unit" => "fn probe<T: Copy>(flag: Bool)".to_string(),
                r => format!("fn probe<T: Copy>(flag: Bool) -> {r}"),
            };
            let p_sig = match p_rt {
                "unit" => "fn probe(flag: Bool)".to_string(),
                "Int" => "fn probe(flag: Bool) -> Int".to_string(),
                r if r.starts_with("->") => format!("fn probe(flag: Bool) {r}"),
                r => format!("fn probe(flag: Bool) -> {r}"),
            };
            let _ = p_sig;
            let p_full_sig = match p_rt {
                "unit" => "fn probe(flag: Bool)".to_string(),
                "Int" => "fn probe(flag: Bool) -> Int".to_string(),
                r if r.starts_with("->") => format!("fn probe(flag: Bool) {r}"),
                r => format!("fn probe(flag: Bool) -> {r}"),
            };
            let psrc = format!(
                "{pre}fn id_t_plain(x: Int) -> Int {{ x }}\n{p_full_sig} {{\n{pb}\n}}\nfn main() {{}}\n"
            );
            let _ = psrc;
            let psrc = format!("{pre}{p_full_sig} {{\n{pb}\n}}\nfn main() {{}}\n");
            let gsrc = format!("{pre}{GEN_DECLS}{g_sig} {{\n{gb}\n}}\nfn main() {{}}\n");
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
                            continue; // exact match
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
            let entry = format!(
                "{label} E = {e}\n  P: {}\n  G: {}",
                fmt_d(&psrc, &rp),
                fmt_d(&gsrc, &rg)
            );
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
