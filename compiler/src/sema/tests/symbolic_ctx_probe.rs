//! Temporary probe for SymbolicParam inner contexts and ResultUse modes (PR #636).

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
fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gu<T: Copy>(x: T) { let k = x; }
"#;

const PLAIN_ID: &str =
    "fn id_t(x: Int) -> Int { x }\nfn id_opt(x: Option<Int>) -> Option<Int> { x }\n";
const GEN_ID: &str =
    "fn id_t<U: Copy>(x: U) -> U { x }\nfn id_opt<U: Copy>(x: Option<U>) -> Option<U> { x }\n";

fn fmt_d(r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{} L{}:{} | {} | {} | sib={}",
            d.code, d.location.line, d.location.column, d.message, d.help, d.sibling_operand
        ),
    }
}

struct Ctx {
    label: &'static str,
    p_sig: &'static str,
    g_sig: &'static str,
    body: &'static str,
}

fn positions() -> Vec<Ctx> {
    vec![
        Ctx {
            label: "ret_stmt",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    return (\n        __E__\n    );",
        },
        Ctx {
            label: "fn_tail",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    (\n        __E__\n    )",
        },
        Ctx {
            label: "let_ann",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    let v: T = (\n        __E__\n    );\n    return v;",
        },
        Ctx {
            label: "opt_some_tail",
            p_sig: "fn probe(x: Int) -> Option<Int>",
            g_sig: "fn probe<T: Copy>(x: T) -> Option<T>",
            body: "    Option::Some(\n        __E__\n    )",
        },
        Ctx {
            label: "opt_some_let",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    let v: Option<T> = (\n        Option::Some(\n            __E__\n        )\n    );\n    return x;",
        },
        Ctx {
            label: "arg_u",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    return id_t(\n        __E__\n    );",
        },
        Ctx {
            label: "arg_opt_u",
            p_sig: "fn probe(x: Int) -> Int",
            g_sig: "fn probe<T: Copy>(x: T) -> T",
            body: "    let w = id_opt(\n        Option::Some(\n            __E__\n        )\n    );\n    return x;",
        },
    ]
}

fn run_case(pos: &Ctx, e: &str) -> (Result<(), Diagnostic>, Result<(), Diagnostic>) {
    let pb = pos.body.replace("__E__", e);
    let p_ann = if pos.label == "let_ann" || pos.label == "opt_some_let" {
        pb.replace(": T =", ": Int =")
            .replace("Option<T>", "Option<Int>")
    } else {
        pb.clone()
    };
    let p_src = format!(
        "{PRELUDE}{PLAIN_ID}{}\n{{\n{p_ann}\n}}\nfn main() {{}}\n",
        pos.p_sig
    );
    let g_src = format!(
        "{PRELUDE}{GEN_ID}{}\n{{\n{pb}\n}}\nfn main() {{}}\n",
        pos.g_sig
    );
    (check_m2(&p_src), check_m2(&g_src))
}

fn bucketize(
    pos: &Ctx,
    e: &str,
    rp: &Result<(), Diagnostic>,
    rg: &Result<(), Diagnostic>,
) -> Option<(String, String)> {
    let key = match (rp, rg) {
        (Ok(()), Ok(())) => return None,
        (Ok(()), Err(y)) => format!("{}: P_OK vs G_{}", pos.label, y.code),
        (Err(x), Ok(())) => format!("{}: P_{} vs G_OK", pos.label, x.code),
        (Err(x), Err(y)) => {
            if x.code != y.code {
                format!("{}: P_{} vs G_{}", pos.label, x.code, y.code)
            } else if x.location.line != y.location.line || x.location.column != y.location.column {
                format!(
                    "{}: POS_DIFF_{} ({}:{} vs {}:{})",
                    pos.label,
                    x.code,
                    x.location.line,
                    x.location.column,
                    y.location.line,
                    y.location.column
                )
            } else if x.message == y.message
                && x.help == y.help
                && x.sibling_operand == y.sibling_operand
            {
                return None;
            } else {
                format!("{}: TEXT_DIFF_{}", pos.label, x.code)
            }
        }
    };
    let entry = format!("{key}\n  E = {e}\n  P: {}\n  G: {}", fmt_d(rp), fmt_d(rg));
    Some((key, entry))
}

fn report(buckets: &[(String, usize, Vec<String>)]) {
    if buckets.is_empty() {
        return;
    }
    let mut out = String::new();
    let mut keys: Vec<_> = buckets.iter().collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, cnt, items) in keys {
        out.push_str(&format!("BUCKET {k} count={cnt}\n"));
        for it in items {
            out.push_str(it);
            out.push('\n');
        }
    }
    let truncated: String = out.chars().take(58000).collect();
    panic!("differential buckets:\n{truncated}");
}

fn push_bucket(buckets: &mut Vec<(String, usize, Vec<String>)>, key: String, entry: String) {
    if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
        b.1 += 1;
        if b.2.len() < 4 {
            b.2.push(entry);
        }
    } else {
        buckets.push((key, 1, vec![entry]));
    }
}

#[test]
fn probe_inner_errors_in_symbolic_positions() {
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
        "gu(1)",
        "(gu(1))",
        "print(1)",
        "(print(1))",
        "\"hello_str\"",
        "parse_res(flag)",
        "(parse_res(flag))",
        "if flag { parse_res(true) } else { parse_res(false) }",
        "{ parse_res(flag) }",
        "Option::None",
        "Option::None(1)",
        "Option::Some()",
        "Result::Ok(1)",
        "parse_res(flag)?",
    ];
    let pos_list = positions();
    let mut buckets = Vec::new();
    for pos in &pos_list {
        for e in bad_exprs {
            let (rp, rg) = run_case(pos, e);
            if let Some((k, entry)) = bucketize(pos, e, &rp, &rg) {
                push_bucket(&mut buckets, k, entry);
            }
        }
    }
    for e in ["parse_res(flag)", "(parse_res(flag))"] {
        let p_src = format!(
            "{PRELUDE}{PLAIN_ID}fn probe(x: Int) -> Int {{\n    {e};\n    return x;\n}}\nfn main() {{}}\n"
        );
        let g_src = format!(
            "{PRELUDE}{GEN_ID}fn probe<T: Copy>(x: T) -> T {{\n    {e};\n    return x;\n}}\nfn main() {{}}\n"
        );
        let rp = check_m2(&p_src);
        let rg = check_m2(&g_src);
        let pos = Ctx {
            label: "stmt_call",
            p_sig: "",
            g_sig: "",
            body: "",
        };
        if let Some((k, entry)) = bucketize(&pos, e, &rp, &rg) {
            push_bucket(&mut buckets, k, entry);
        }
    }
    report(&buckets);
}

#[test]
fn probe_legal_exprs_in_arg_u_never_rejected() {
    let good_exprs = [
        "1",
        "one()",
        "true",
        "truth()",
        "gi(1)",
        "if flag { 1 } else { 2 }",
        "if flag { true } else { false }",
        "{ let k = 1; k }",
        "parse_res(flag)?",
        "opt_int_local()",
        "{ 7 }",
    ];
    let mut failures = Vec::new();
    for pos in positions().iter().filter(|p| p.label == "arg_u") {
        for e in good_exprs {
            let (rp, rg) = run_case(pos, e);
            if rp.is_err() || rg.is_err() {
                failures.push(format!(
                    "{} E={e}\n  P: {}\n  G: {}",
                    pos.label,
                    fmt_d(&rp),
                    fmt_d(&rg)
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn probe_plain_caller_template_arg_inner_errors() {
    // A non-generic function (and main) calling a template `id_t(arg)` with a
    // buggy concrete `arg`: inner argument errors should be reported at the
    // argument before any outer template inference (`E1138`) / Copy (`E1137`) error,
    // and never expose `__mono_` names.
    let args = [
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
        "gu(1)",
        "(gu(1))",
        "print(1)",
        "(print(1))",
        "parse_res(flag)",
        "(parse_res(flag))",
        "{ parse_res(flag) }",
        "parse_res(flag)?",
        "1 + missing_var2",
        "(u()) + 1",
    ];
    let wrappers = [
        (
            "let_init",
            "fn caller(x: Int)",
            "    let v = id_t(\"__E__\");\n    print(1);",
        ),
        (
            "return_val",
            "fn caller(x: Int) -> Int",
            "    return id_t(\"__E__\");",
        ),
        (
            "arg_of_take_int",
            "fn caller(x: Int)",
            "    take_int(id_t(\"__E__\"));\n    print(1);",
        ),
        (
            "cond_if",
            "fn caller(x: Int)",
            "    if id_t(\"__E__\") { print(1); }",
        ),
    ];
    type Bk = (String, usize, Vec<String>);
    let mut buckets: Vec<Bk> = Vec::new();
    for (wl, sig, tpl) in wrappers {
        for a in args {
            let body = tpl.replace("\"__E__\"", a);
            let src = format!("{PRELUDE}{GEN_ID}{sig} {{\n{body}\n}}\nfn main() {{}}\n");
            let rg = check_m2(&src);
            let key = match &rg {
                Ok(()) => format!("{wl}: G_OK"),
                Err(d) => {
                    let leak = d.message.contains("__mono_")
                        || d.help.contains("__mono_")
                        || d.reason.contains("__mono_");
                    format!(
                        "{wl}: {}@{}:{}{}",
                        d.code,
                        d.location.line,
                        d.location.column,
                        if leak { "_MONO_LEAK" } else { "" }
                    )
                }
            };
            let entry = format!("{key}\n  E = {a}\n  G: {}", fmt_d(&rg));
            if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
                b.1 += 1;
                if b.2.len() < 6 {
                    b.2.push(entry);
                }
            } else {
                buckets.push((key, 1, vec![entry]));
            }
        }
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
        out.chars().take(30000).collect::<String>()
    );
}
