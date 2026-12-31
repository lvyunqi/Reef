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

fn fmt_d(src: &str, r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{} L{}:{} | {} | {}",
            d.code, d.location.line, d.location.column, d.message, d.help
        ),
    }
}

fn bodies_for(exprs: &[&str], shells: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for e in exprs {
        for sh in shells {
            out.push(sh.replace("__V__", e));
        }
    }
    out
}

#[test]
fn probe_a_legal_concrete_in_symbolic_positions_never_rejected() {
    // Legal concrete non-T expressions of a given type K placed into positions
    // expecting T (where T will be instantiated with K). Must NEVER fail definition-site precheck.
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
        "(1 + 2) * 3",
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
    let int_with_src = int_exprs.join("\n");
    let _ = int_with_src;
    // Define a non-generic helper opt_int_local in prelude variant.
    let pre = format!("{PRELUDE}fn opt_int_local() -> Option<Int> {{ Option::Some(3) }}\n");

    // Position shells parameterised by type variable X (either T or Int/Bool).
    // Keep exact line/column identical by keeping __X__ always 1 or 3 chars on its own line.
    let pos_templates: Vec<(&str, &str, &str)> = vec![
        (
            "ret_direct",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\n__B__\n}}",
            "return __V__;",
        ),
        (
            "tail_direct",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\n__B__\n}}",
            "__V__",
        ),
        (
            "let_annot",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\nlet v: XANN = __V__;\nreturn __R__;\n}}",
            "init",
        ),
        (
            "call_t_arg",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\nlet v = id_t(__V__);\nreturn __R__;\n}}",
            "call",
        ),
        (
            "call_opt_arg",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\nlet v = opt_t(Option::Some(__V__));\nreturn __R__;\n}}",
            "callopt",
        ),
        (
            "opt_some_wrap",
            "fn probe<XSIG>(flag: Bool) -> Option<XRETIN> {{\nOption::Some(__V__)\n}}",
            "optsome",
        ),
        (
            "block_in_t",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\nreturn { let k = 1; __V__ };\n}}",
            "blk",
        ),
        (
            "if_in_t",
            "fn probe<XSIG>(flag: Bool) -> XRET {{\nreturn if flag { __V__ } else { __ALT__ };\n}}",
            "ifin",
        ),
    ];

    let mut failures = Vec::new();
    for (name, f_tmpl, kind) in &pos_templates {
        for (val_name, vals, alt, scalar) in [
            ("Int", &int_exprs[..], "0", "Int"),
            ("Bool", &bool_exprs[..], "false", "Bool"),
        ] {
            let xann = if *name == "opt_some_wrap" {
                format!("Option<{val_name}>")
            } else {
                val_name.to_string()
            };
            for e in vals {
                let mut p_src = String::new();
                let mut g_src = String::new();
                let _ = xann;
                // Build plain and template concrete function bodies from same shape
                if *name == "ret_direct" {
                    let pb = kind.replace("__V__", e);
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {val_name} {{\n{pb}\n}}\nfn main() {{}}\n"
                    );
                    let gb = kind.replace("__V__", e);
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\n{gb}\n}}\nfn main() {{}}\n"
                    );
                } else if *name == "tail_direct" {
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {val_name} {{\n{e}\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\n{e}\n}}\nfn main() {{}}\n"
                    );
                } else if *name == "let_annot" {
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {val_name} {{\nlet v: {val_name} = {e};\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v: T = {e};\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                } else if *name == "call_t_arg" {
                    p_src = format!(
                        "{pre}{GEN_DECLS}fn probe(flag: Bool) -> {val_name} {{\nlet v = id_i({e});\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    let _ = p_src;
                    p_src = format!(
                        "{pre}fn id_same(x: {val_name}) -> {val_name} {{ x }}\nfn probe(flag: Bool) -> {val_name} {{\nlet v = id_same({e});\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v = id_t({e});\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    // For id_t inner call, `let v = id_t(E)` returns type of E, which equals T here.
                } else if *name == "call_opt_arg" {
                    let opt_name = if val_name == "Int" {
                        "take_oi"
                    } else {
                        "take_ob"
                    };
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {scalar} {{\nlet v = {opt_name}(Option::Some({e}));\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nlet v = opt_t(Option::Some({e}));\nreturn v;\n}}\nfn main() {{}}\n"
                    );
                    // Return type of opt_t(Option::Some(E)) is Option<Int>, not T! Fix: test in Option<X> position instead below.
                    continue;
                } else if *name == "opt_some_wrap" {
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> Option<{val_name}> {{\nOption::Some({e})\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> Option<T> {{\nOption::Some({e})\n}}\nfn main() {{}}\n"
                    );
                } else if *name == "block_in_t" {
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {val_name} {{\nreturn {{ let k = 1; {e} }};\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nreturn {{ let k = 1; {e} }};\n}}\nfn main() {{}}\n"
                    );
                } else {
                    p_src = format!(
                        "{pre}fn probe(flag: Bool) -> {val_name} {{\nreturn if flag {{ {e} }} else {{ {alt} }};\n}}\nfn main() {{}}\n"
                    );
                    g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) -> T {{\nreturn if flag {{ {e} }} else {{ {alt} }};\n}}\nfn main() {{}}\n"
                    );
                }
                let rp = check_m2(&p_src);
                let rg = check_m2(&g_src);
                if rp.is_err() || rg.is_err() {
                    failures.push(format!(
                        "{name}/{val_name}: E = {e}\n  P: {}\n  G: {}",
                        fmt_d(&p_src, &rp),
                        fmt_d(&g_src, &rg)
                    ));
                }
            }
        }
    }

    // Also explicit Option<X> positions via let annotation and template param Option<U>:
    for (val_name, vals) in [("Int", &int_exprs[..]), ("Bool", &bool_exprs[..])] {
        for e in vals {
            for wrapper in [
                "let w: Option<__X__> = Option::Some(__V__);",
                "let w = opt_t(Option::Some(__V__));",
            ] {
                if wrapper.contains("let w = opt_t") {
                    let p_src = format!(
                        "{pre}fn id_opt(x: Option<{val_name}>) -> Option<{val_name}> {{ x }}\nfn probe(flag: Bool) {{\nlet w = id_opt(Option::Some({e}));\n}}\nfn main() {{}}\n"
                    );
                    let g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool) {{\n{body}\n}}\nfn main() {{}}\n",
                        body = wrapper.replace("__V__", e)
                    );
                    let rp = check_m2(&p_src);
                    let rg = check_m2(&g_src);
                    if rp.is_err() || rg.is_err() {
                        failures.push(format!(
                            "opt_arg/{val_name}: E = {e}\n  P: {}\n  G: {}",
                            fmt_d(&p_src, &rp),
                            fmt_d(&g_src, &rg)
                        ));
                    }
                } else {
                    let p_src = format!(
                        "{pre}fn probe(flag: Bool) {{\n{}\n}}\nfn main() {{}}\n",
                        wrapper.replace("__X__", val_name).replace("__V__", e)
                    );
                    let g_src = format!(
                        "{pre}{GEN_DECLS}fn probe<T: Copy>(flag: Bool) {{\n{}\n}}\nfn main() {{}}\n",
                        wrapper.replace("__X__", "T").replace("__V__", e)
                    );
                    let rp = check_m2(&p_src);
                    let rg = check_m2(&g_src);
                    if rp.is_err() || rg.is_err() {
                        failures.push(format!(
                            "opt_let/{val_name}: E = {e}\n  P: {}\n  G: {}",
                            fmt_d(&p_src, &rp),
                            fmt_d(&g_src, &rg)
                        ));
                    }
                }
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
    let _ = bodies_for;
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
