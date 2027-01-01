//! Temporary round 16b three-way differential probe (not for merge).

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

fn repair_rel(d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { text, .. } => format!("rep:{text}"),
            crate::diag::RepairAction::Append { text } => format!("app:{text}"),
        })
        .collect()
}

fn fmt_diag(res: &Result<(), Diagnostic>) -> String {
    match res {
        Ok(()) => "OK".to_string(),
        Err(d) => {
            format!(
                "{}|line{}|col{}|{}|{}|help={}|reps={:?}",
                d.code,
                d.location.line,
                d.location.column,
                d.message,
                d.reason,
                d.help,
                repair_rel(d)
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

fn main_src(ret: &str, sample: &str) -> String {
    let fn_part = format!("probe({sample}, 1, true)");
    if ret.starts_with("Result<") {
        return format!(
            "fn main() {{\n    match {fn_part} {{\n        Result::Ok(v) => {{ discard v; }},\n        Result::Err(e) => {{ discard e; }},\n    }}\n}}\n"
        );
    }
    if ret.is_empty() {
        return format!("fn main() {{\n    {fn_part};\n}}\n");
    }
    format!("fn main() {{\n    discard {fn_part};\n}}\n")
}

#[test]
fn sweep_r16b_three_way_tail_and_return_parity() {
    let cases: Vec<(&str, &str, &str)> = vec![
        ("Int", "", "t"),
        ("Int", "", "n + 1"),
        ("Int", "", "gi(n)"),
        ("Int", "", "gb(b)"),
        ("Int", "", "t_id(n)"),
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
        ("Color", "", "Color::Green(n)"),
        ("Color", "", "t_id(Color::Red)"),
        ("Color", "", "t"),
        ("Int", "    if n > 1 { return gi(n); }", "t_id(n)"),
        ("Int", "    let x = if b { gi(n) } else { n };", "t_id(x)"),
        ("Int", "", "match n { 0 => { gi(n) }, _ => { t_id(n) }, }"),
        ("Bool", "", "match n { 0 => { gb(b) }, _ => { t_id(b) }, }"),
        ("Bool", "", "match n { 0 => { gb(b) }, _ => { gi(n) }, }"),
        ("Int", "", "if b { gi(n) } else { t_id(n) }"),
        ("Int", "", "if b { t } else { n }"),
        ("Bool", "", "if b { t } else { b }"),
        ("Int", "    while n > 0 { break; }", "t_id(n)"),
        ("Int", "    loop { break; }", "t_id(n)"),
        ("", "    discard t;", "gi(n)"),
        ("", "    discard n;", "t_id(n)"),
        ("Result<Int, NetErr>", "", "Result::Ok(n)"),
        ("Result<Int, NetErr>", "", "t_int(n)"),
        (
            "Result<Int, NetErr>",
            "    let x = t_int(n)?;",
            "Result::Ok(x)",
        ),
        ("Result<Int, NetErr>", "    let x = t_int(n)?;", "t"),
    ];

    let mut total = 0usize;
    let mut mismatches = 0usize;
    let mut codes_diff = 0usize;
    let mut out = String::new();

    for (i, (ret, body, tail)) in cases.iter().enumerate() {
        let tys = if ret.contains("@T@") || tail.contains('t') || body.contains(": @T@") {
            vec!["Int", "Bool"]
        } else {
            vec!["Int"]
        };
        for t_ty in tys {
            let sample = if t_ty == "Int" { "3" } else { "true" };
            let r_p = ret.replace("@T@", t_ty);
            let b_p = body.replace("@T@", t_ty);
            let tl_p = tail.replace("@T@", t_ty);
            let sig_p = if r_p.is_empty() {
                format!("fn probe(t: {t_ty}, n: Int, b: Bool)")
            } else {
                format!("fn probe(t: {t_ty}, n: Int, b: Bool) -> {r_p}")
            };
            let plain_src = format!(
                "{PRE}{sig_p} {{\n{b_p}\n    {tl_p}\n}}\n{}",
                main_src(&r_p, sample)
            );
            let sig_g = if ret.is_empty() {
                "fn probe<T: Copy>(t: T, n: Int, b: Bool)".to_string()
            } else {
                format!("fn probe<T: Copy>(t: T, n: Int, b: Bool) -> {ret}")
            };
            let gen_src = format!(
                "{PRE}{sig_g} {{\n{body}\n    {tail}\n}}\n{}",
                main_src(ret, sample)
            );
            let dp = check_m2(&plain_src);
            let dg = check_m2(&gen_src);
            total += 1;
            let same = match (&dp, &dg) {
                (Ok(()), Ok(())) => true,
                (Err(a), Err(b)) => {
                    a.code == b.code
                        && a.message == b.message
                        && a.reason == b.reason
                        && a.help == b.help
                        && repair_rel(a) == repair_rel(b)
                }
                _ => false,
            };
            if !same {
                mismatches += 1;
                let ca = match &dp {
                    Ok(()) => "OK",
                    Err(d) => d.code,
                };
                let cg = match &dg {
                    Ok(()) => "OK",
                    Err(d) => d.code,
                };
                if ca != cg {
                    codes_diff += 1;
                }
                let _ = writeln!(
                    out,
                    "MISMATCH idx={i} t_ty={t_ty} ret={ret}\n  BODY={body}\n  TAIL={tail}\n  PLAIN={}\n  GEN  ={}",
                    fmt_diag(&dp),
                    fmt_diag(&dg),
                );
            }
        }
    }
    panic!("R16_SUMMARY total={total} mismatches={mismatches} codes_diff={codes_diff}\n{out}");
}
