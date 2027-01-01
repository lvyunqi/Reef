//! Temporary round 16 three-way differential probe (not for merge).
//! Compares template precheck on instantiated templates with ordinary
//! `Checker` on the same program with `T` textually replaced by a concrete type,
//! and with monomorphized instance checking.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::fmt::Write;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = match lex_with_edition(source, Edition::M2) {
        Ok(t) => t,
        Err(d) => return Err(d),
    };
    let program = match parse_with_edition(&tokens, Edition::M2) {
        Ok(p) => p,
        Err(d) => return Err(d),
    };
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repair_texts(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{text}", &source[*start..*end])
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn fmt_diag(src: &str, res: &Result<(), Diagnostic>) -> String {
    match res {
        Ok(()) => "OK".to_string(),
        Err(d) => {
            let reps = repair_texts(src, d);
            format!(
                "{}|{}|{}|{}|{:?}",
                d.code, d.location.line, d.message, d.reason, d.help
            ) + "|"
                + &reps.join(";")
        }
    }
}

fn fmt_rel(src: &str, res: &Result<(), Diagnostic>, baseline_marker: &str) -> String {
    match res {
        Ok(()) => "OK".to_string(),
        Err(d) => {
            let reps = repair_texts(src, d);
            let rel: Vec<String> = reps
                .iter()
                .map(|r| {
                    // Drop absolute offsets when comparing templates whose header width differs.
                    if let Some(idx) = r.find(':') {
                        if let Some(idx2) = r[idx + 1..].find(':') {
                            return r[idx + 1 + idx2 + 1..].to_string();
                        }
                    }
                    r.clone()
                })
                .collect();
            let _ = baseline_marker;
            format!(
                "{}|{}|{}|{}|{:?}|{}",
                d.code,
                d.location.line,
                d.message,
                d.reason,
                d.help,
                rel.join(";")
            )
        }
    }
}

const PRE: &str = r#"record Point { x: Int, y: Int }
record Pair { first: Int, second: Int }
variant Color { Red, Green(Int), Blue }
variant Shape { Dot, Circle(Int), Rect(Pair) }
variant NetErr { Timeout, Refused(Int) }
variant AppErr { Denied(Int), Broken }
fn u() {}
fn gi(v: Int) -> Int { v }
fn gb(v: Bool) -> Bool { v }
fn gp(v: Point) -> Point { v }
fn gc(v: Color) -> Color { v }
fn gu(v: Int) {}
fn t_int(x: Int) -> Int { x }
fn t_bool(x: Bool) -> Bool { x }
fn t_id<T: Copy>(x: T) -> T { x }
fn t_wrap<U: Copy>(x: U) -> Option<U> { Option::Some(x) }
"#;

fn build_plain(ret: &str, body: &str, tail: &str, t_ty: &str) -> String {
    let body_s = body.replace("@T@", t_ty);
    let tail_s = tail.replace("@T@", t_ty);
    let ret_s = ret.replace("@T@", t_ty);
    format!(
        "{PRE}fn probe(t: {t_ty}, n: Int, b: Bool) -> {ret_s} {{\n{body_s}\n    {tail_s}\n}}\nfn main() {{ let r = probe({}, 1, true); let _ = r; }}\n",
        match t_ty {
            "Int" => "3",
            "Bool" => "true",
            "Point" => "Point(x: 1, y: 2)",
            "Color" => "Color::Red",
            _ => "3",
        }
    )
}

fn build_generic(ret: &str, body: &str, tail: &str, call_ty: &str) -> String {
    let sample = match call_ty {
        "Int" => "3",
        "Bool" => "true",
        "Point" => "Point(x: 1, y: 2)",
        "Color" => "Color::Red",
        _ => "3",
    };
    format!(
        "{PRE}fn probe<T: Copy>(t: T, n: Int, b: Bool) -> {ret} {{\n{body}\n    {tail}\n}}\nfn main() {{ let r = probe({sample}, 1, true); match r {{ Option::Some(_) => {{ print(1); }}, Option::None => {{ print(0); }}, Result::Ok(_) => {{ print(1); }}, Result::Err(_) => {{ print(0); }}, _ => {{ print(9); }} }}\n" .replace(
        "match r { Option::Some(_) => { print(1); }, Option::None => { print(0); }, Result::Ok(_) => { print(1); }, Result::Err(_) => { print(0); }, _ => { print(9); } }",
        "discard r;"
    ))
}

#[test]
fn sweep_r16_three_way_tail_and_return_parity() {
    let cases: Vec<(&str, &str, &str)> = vec![
        ("Int", "", "t"),
        ("Int", "", "n + 1"),
        ("Int", "", "gi(n)"),
        ("Int", "", "gb(b)"),
        ("Int", "", "t_id(n)"),
        ("Int", "", "t"),
        ("Bool", "", "t_id(b)"),
        ("Bool", "", "t"),
        ("Bool", "", "n"),
        ("Bool", "", "n + 1"),
        ("Bool", "", "if b { n } else { 0 }"),
        ("Bool", "    if b { return true; }", "n"),
        ("Bool", "    if n > 0 { return n; }", "n + 1"),
        ("Bool", "    return true;", "n + 1"),
        ("Bool", "", "t_id(t)"),
        ("Int", "    let x: Int = gi(n);", "t_id(x)"),
        ("Option<Int>", "", "t_wrap(n)"),
        ("Option<Int>", "", "Option::Some(n)"),
        ("Option<Int>", "", "Option::None"),
        (
            "Option<Int>",
            "    if b { return Option::None; }",
            "t_wrap(n)",
        ),
        ("Option<@T@>", "", "Option::Some(t)"),
        ("Option<@T@>", "", "t_wrap(t)"),
        (
            "Option<@T@>",
            "    if b { return Option::Some(t); }",
            "Option::None",
        ),
        (
            "Int",
            "    let v: Option<Int> = Option::Some(n);",
            "t_id(n)",
        ),
        ("Int", "    let v: Option<Int> = Option::None;", "t_id(n)"),
        ("Int", "    let v = t_id(n);", "v"),
        ("Int", "    let v: @T@ = t;", "gi(n)"),
        ("Int", "    let v: Int = t;", "n"),
        ("Int", "    let v: Int = n + 1;", "t"),
        ("Int", "    let v: Bool = n;", "n"),
        ("Int", "    let v: Bool = b;", "n"),
        ("Point", "", "Point(x: n, y: 2)"),
        ("Point", "", "t_id(Point(x: 1, y: 2))"),
        ("Point", "", "t"),
        ("Point", "", "Point(x: n, y: n)"),
        ("Color", "", "Color::Green(n)"),
        ("Color", "", "t_id(Color::Red)"),
        ("Color", "", "t"),
        ("Int", "    if n > 1 { return gi(n); }", "t_id(n)"),
        (
            "Int",
            "    match n { 0 => { return 1; }, _ => { discard gi(n); }, }",
            "t_id(n)",
        ),
        ("Int", "    let x = if b { gi(n) } else { n };", "t_id(x)"),
        ("Int", "", "match n { 0 => { gi(n) }, _ => { t_id(n) }, }"),
        ("Bool", "", "match n { 0 => { gb(b) }, _ => { t_id(b) }, }"),
        ("Bool", "", "match n { 0 => { gb(b) }, _ => { gi(n) }, }"),
        ("Int", "", "if b { gi(n) } else { t_id(n) }"),
        ("Int", "", "if b { t } else { n }"),
        ("Bool", "", "if b { t } else { b }"),
        ("Int", "    while n > 0 { break; }", "t_id(n)"),
        ("Int", "    loop { break; }", "t_id(n)"),
        ("", "    discard t;", "discard gi(n)"),
        ("", "    discard n;", "t_id(n)"),
        ("", "    t_id(n);", "gi(n)"),
        ("Int", "", "parse_bad(t)"),
        ("Result<Int, NetErr>", "", "Result::Ok(n)"),
        ("Result<Int, NetErr>", "", "t_int(n)"),
        (
            "Result<Int, NetErr>",
            "    let x = t_int(n)?;",
            "Result::Ok(x)",
        ),
    ];

    // Append explicit error-domain helper for last Result cases if referenced.
    let pre_extra = "fn parse_bad(x: Int) -> Int { x }\n";

    let mut total = 0usize;
    let mut mismatches = 0usize;
    let mut codes_diff = 0usize;
    let mut out = String::new();

    for (i, (ret, body, tail)) in cases.iter().enumerate() {
        let ret_plain = if ret.is_empty() { "" } else { ret };
        // Build generic source cleanly with valid main using discard
        let tys =
            if ret.contains("@T@") || tail.contains(" t") || tail == &"t" || body.contains(": @T@")
            {
                vec!["Int", "Bool"]
            } else {
                vec!["Int"]
            };
        for t_ty in tys {
            let r_p = ret_plain.replace("@T@", t_ty);
            let b_p = body.replace("@T@", t_ty);
            let tl_p = tail.replace("@T@", t_ty);
            let sig_p = if r_p.is_empty() {
                format!("fn probe(t: {t_ty}, n: Int, b: Bool)")
            } else {
                format!("fn probe(t: {t_ty}, n: Int, b: Bool) -> {r_p}")
            };
            let plain_src = format!(
                "{PRE}{pre_extra}{sig_p} {{\n{b_p}\n    {tl_p}\n}}\nfn main() {{ discard probe({}, 1, true); }}\n",
                if t_ty == "Int" { "3" } else { "true" }
            );
            let r_g = ret_plain;
            let sig_g = if r_g.is_empty() {
                "fn probe<T: Copy>(t: T, n: Int, b: Bool)".to_string()
            } else {
                format!("fn probe<T: Copy>(t: T, n: Int, b: Bool) -> {r_g}")
            };
            let sample = if t_ty == "Int" { "3" } else { "true" };
            let gen_src = format!(
                "{PRE}{pre_extra}{sig_g} {{\n{body}\n    {tail}\n}}\nfn main() {{ discard probe({sample}, 1, true); }}\n"
            );
            let dp = check_m2(&plain_src);
            let dg = check_m2(&gen_src);
            total += 1;
            let res_p = fmt_rel(&plain_src, &dp, "");
            let res_g = fmt_rel(&gen_src, &dg, "");
            let same = match (&dp, &dg) {
                (Ok(()), Ok(())) => true,
                (Err(a), Err(b)) => {
                    a.code == b.code
                        && a.message == b.message
                        && a.reason == b.reason
                        && a.help == b.help
                        && repair_texts(&plain_src, a)
                            .iter()
                            .map(|s| s.split(':').skip(2).collect::<Vec<_>>().join(":"))
                            .collect::<Vec<_>>()
                            == repair_texts(&gen_src, b)
                                .iter()
                                .map(|s| s.split(':').skip(2).collect::<Vec<_>>().join(":"))
                                .collect::<Vec<_>>()
                }
                _ => false,
            };
            if !same {
                mismatches += 1;
                if a_code(&dp) != a_code(&dg) {
                    codes_diff += 1;
                }
                let _ = writeln!(
                    out,
                    "MISMATCH idx={i} t_ty={t_ty} ret={ret}\n  BODY={body}\n  TAIL={tail}\n  PLAIN={}\n  GEN  ={}\n  GEN_RAW={}",
                    fmt_diag(&plain_src, &dp),
                    fmt_diag(&gen_src, &dg),
                    res_g
                );
            }
            let _ = res_p;
        }
    }
    eprintln!("R16_SUMMARY total={total} mismatches={mismatches} codes_diff={codes_diff}\n{out}");
}

fn a_code(r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => d.code.to_string(),
    }
}
