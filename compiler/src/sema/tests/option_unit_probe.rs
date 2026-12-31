//! Temporary differential probe for PR #634 (strict parse-checked).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn parse_m2(source: &str) -> Result<crate::ast::Program, String> {
    let tokens = lex_with_edition(source, Edition::M2)
        .map_err(|d| format!("LEX {} {}", d.code, d.message))?;
    parse_with_edition(&tokens, Edition::M2).map_err(|d| format!("SYN {} {}", d.code, d.message))
}

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let program = parse_m2(source).map_err(|m| {
        Diagnostic::new(
            crate::diag::codes::E0201,
            crate::diag::Location { line: 0, column: 0 },
            m.clone(),
            m.clone(),
            m,
        )
    })?;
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
record BoxP { inner: Point, ok: Bool }
variant Color { Red, Green(Int) }
variant Wrap { W(Int), U, B(Bool) }
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn opt_int(b: Bool) -> Option<Int> {
    if b { Option::Some(1) } else { Option::None }
}
fn opt_bool(b: Bool) -> Option<Bool> {
    if b { Option::Some(true) } else { Option::None }
}
fn wrap_v(b: Bool) -> Wrap {
    if b { Wrap::W(1) } else { Wrap::U }
}
fn color_v(b: Bool) -> Color {
    if b { Color::Red } else { Color::Green(2) }
}
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_opt(x: Option<Int>) -> Int { 1 }
fn take_uopt(b: Bool, x: Option<Bool>) -> Bool { b }
fn parse_u(b: Bool) -> Result<Bool, ParseError> {
    if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gopt<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gw<T: Copy>(x: T) -> Wrap { let k = x; Wrap::W(1) }
fn gc<T: Copy>(x: T) -> Color { let k = x; Color::Green(1) }
"#;
const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gopt(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn gw(x: Int) -> Wrap { let k = x; Wrap::W(1) }
fn gc(x: Int) -> Color { let k = x; Color::Green(1) }
"#;

fn fmt_diag(src: &str, d: Option<&Diagnostic>) -> String {
    match d {
        None => "OK".to_string(),
        Some(d) => format!(
            "{} L{}:{} | {} | reason: {} | help: {} | repairs: {:?}",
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

type Buckets = Vec<(String, usize, Vec<String>)>;

fn run_one(buckets: &mut Buckets, label: &str, sig_p: &str, sig_g: &str, body: &str) {
    let plain_src = format!("{COMMON}{PLAIN_DECLS}{sig_p} {{\n{body}\n}}\nfn main() {{}}\n");
    let gen_src = format!("{COMMON}{GEN_DECLS}{sig_g} {{\n{body}\n}}\nfn main() {{}}\n");
    let pp = parse_m2(&plain_src);
    let pg = parse_m2(&gen_src);
    if pp.is_err() || pg.is_err() {
        let key = format!(
            "PARSE_FAIL {:?} / {:?}",
            pp.as_ref().err().map(|e| e.as_str()),
            pg.as_ref().err().map(|e| e.as_str())
        );
        if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
            b.1 += 1;
            if b.2.len() < 2 {
                b.2.push(format!("{label} | {body}"));
            }
        } else {
            buckets.push((key, 1, vec![format!("{label} | {body}")]));
        }
        return;
    }
    let dp = check_m2(&plain_src).err();
    let dg = check_m2(&gen_src).err();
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
                && repair_texts(&plain_src, x) == repair_texts(&gen_src, y)
        }
        _ => false,
    };
    if !matched {
        let key = format!(
            "{} vs {}",
            dp.as_ref().map_or("OK", |d| d.code),
            dg.as_ref().map_or("OK", |d| d.code)
        );
        if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == key) {
            b.1 += 1;
            if b.2.len() < 4 {
                b.2.push(format!(
                    "[{label}] {body}\n  P: {}\n  G: {}",
                    fmt_diag(&plain_src, dp.as_ref()),
                    fmt_diag(&gen_src, dg.as_ref())
                ));
            }
        } else {
            buckets.push((
                key,
                1,
                vec![format!(
                    "[{label}] {body}\n  P: {}\n  G: {}",
                    fmt_diag(&plain_src, dp.as_ref()),
                    fmt_diag(&gen_src, dg.as_ref())
                )],
            ));
        }
    }
}

fn report(label: &str, b: Buckets) -> String {
    if b.is_empty() {
        return format!("\n=== {label}: ALL MATCH ===\n");
    }
    let mut out = format!("\n=== {label} ===\n");
    for (k, cnt, items) in b {
        out.push_str(&format!("BUCKET {k} count={cnt}\n"));
        for it in items {
            out.push_str(it.as_str());
            out.push('\n');
        }
    }
    out
}

fn assert_all(label: &str, b: Buckets) {
    let out = report(label, b);
    assert!(
        out.contains("ALL MATCH"),
        "{}",
        out.chars().take(28000).collect::<String>()
    );
}

fn tail_for(ret: &str) -> &'static str {
    match ret {
        "" => "print(0);",
        "Bool" => "return false;",
        "Point" => "return Point(x: 1, y: 2);",
        r if r.starts_with("Result<Int") => "return parse_res(true);",
        r if r.starts_with("Result<Bool") => "return parse_u(true);",
        _ => "return 0;",
    }
}

fn run_bodies_multi(label: &str, bodies: &[String], rets: &[&str], buckets: &mut Buckets) {
    for ret in rets {
        let retsig = if ret.is_empty() {
            String::new()
        } else {
            format!(" -> {ret}")
        };
        let sig_p = format!("fn probe(flag: Bool, n: Int){retsig}");
        let sig_g = format!("fn probe<T: Copy>(t: T, flag: Bool, n: Int){retsig}");
        for body in bodies {
            run_one(buckets, label, &sig_p, &sig_g, body);
        }
    }
}

#[test]
fn probe_s1_let_infer_diverging() {
    let mut b = Vec::new();
    let inits = [
        "{ let k = gi(1); return 5; }",
        "{ let k = gi(1); return true; }",
        "if flag { let k = gi(1); return 5; } else { return 6; }",
        "if flag { return gi(1); } else { let k = gi(1); return 7; }",
        "{ let k = gi(1); return gi(2); }",
        "{ let k = gi(1); }",
        "gu(1)",
    ];
    let uses = [
        "let a = __E__;",
        "let a: Int = __E__;",
        "let a: Bool = __E__;",
    ];
    let tails = [
        "let q: Bool = a;",
        "let q: Int = a;",
        "if a { print(1); }",
        "let w = a + 1;",
        "let w = a && true;",
        "let z = a == 1;",
        "let z = a == true;",
        "let z = take_int(a);",
        "let z = take_bool(a);",
        "print(a);",
    ];
    let mut bodies = Vec::new();
    for ret in ["Int", "Bool", ""] {
        for init in &inits {
            for sh in &uses {
                for ut in &tails {
                    bodies.push(format!(
                        "{}\n{}\n{}",
                        sh.replace("__E__", init),
                        ut,
                        tail_for(ret)
                    ));
                }
            }
        }
    }
    // Also explicit return_type ret_sig suffix properly formatted:
    for ret in ["Int", "Bool", ""] {
        let retsig = if ret.is_empty() {
            String::new()
        } else {
            format!(" -> {ret}")
        };
        let sig_p = format!("fn probe(flag: Bool, n: Int){retsig}");
        let sig_g = format!("fn probe<T: Copy>(t: T, flag: Bool, n: Int){retsig}");
        for init in &inits {
            for sh in &uses {
                for ut in &tails {
                    let body = format!("{}\n{}\n{}", sh.replace("__E__", init), ut, tail_for(ret));
                    run_one(&mut b, "s1", &sig_p, &sig_g, &body);
                }
            }
        }
    }
    let _ = bodies;
    assert_all("s1_let_infer_diverging", b);
}

#[test]
fn probe_s2_option_cases() {
    let mut b = Vec::new();
    let vals = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "u()",
        "(gu(1))",
        "Option::None",
        "Option::None(1)",
        "Option::None(gu(1))",
        "Option::Some(missing_xyz)",
        "Option::None(missing_xyz)",
        "print(1)",
        "if flag { gu(1) } else { 1 }",
        "if flag { gi(1) } else { true }",
        "{ let k = gi(1); u() }",
        "gr(1)",
    ];
    let mut exprs = Vec::new();
    for v in vals {
        exprs.push(format!("Option::Some({v})"));
        exprs.push(format!("Option::None({v})"));
        exprs.push(format!("Option::Some(({v}))"));
    }
    exprs.push("Option::Some".to_string());
    exprs.push("Option::None".to_string());
    exprs.push("Option::Some()".to_string());
    exprs.push("Option::None()".to_string());
    let shells = [
        "let a = __E__;",
        "let a: Option<Int> = __E__;",
        "let a: Option<Bool> = __E__;",
        "return __E__;",
        "let a = take_opt(__E__);",
        "print(__E__);",
        "discard __E__;",
        "{ __E__ }",
        "let a = match opt_int(true) { Option::None => { 1 }, Option::Some(v) => { __E__ } };",
        "let a = if flag { __E__ } else { opt_int(false) };",
    ];
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in &shells {
            let b_str = sh.replace("__E__", e);
            let body = if b_str.ends_with(';') {
                format!("{b_str}\nprint(1);")
            } else {
                b_str
            };
            bodies.push(body);
        }
    }
    run_bodies_multi("s2", &bodies, &["Int", "Bool", "Option<Int>"], &mut b);
    // Also Option<Bool> return specifically for take_uopt shells:
    let retsig = " -> Option<Bool>";
    for e in &exprs {
        let body = format!("return {e};\nreturn Option::Some(true);");
        run_one(
            &mut b,
            "s2_optb_ret",
            "fn probe(flag: Bool, n: Int) -> Option<Bool>",
            "fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> Option<Bool>",
            &body,
        );
    }
    let _ = retsig;
    assert_all("s2_option_cases", b);
}

#[test]
fn probe_s3_result_cases() {
    let mut b = Vec::new();
    let vals = [
        "Result::Ok(gi(1))",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Ok(gb(1))",
        "Result::Ok(gu(1))",
        "Result::Bad(1)",
        "Result::Ok",
        "Result::Ok()",
        "Result::Ok(missing_r)",
    ];
    let shells = [
        "let a = __E__;",
        "return __E__;",
        "let a = __E__?;",
        "print(__E__);",
        "discard __E__;",
        "return if flag { __E__ } else { parse_res(false) };",
        "{ __E__ }",
        "let a = { let k = gi(1); __E__ };",
        "let a = if flag { let k = gi(1); __E__ } else { parse_res(true) };",
        "match opt_int(true) { Option::None => { __E__ }, Option::Some(v) => { parse_res(true) } }",
        "return match opt_int(true) { Option::None => { __E__ }, Option::Some(v) => { parse_res(false) } };",
    ];
    let mut bodies = Vec::new();
    for e in &vals {
        for sh in &shells {
            let b_str = sh.replace("__E__", e);
            let body = if b_str.ends_with(';') {
                format!("{b_str}\nprint(1);")
            } else {
                b_str
            };
            bodies.push(body);
        }
    }
    run_bodies_multi(
        "s3",
        &bodies,
        &[
            "Int",
            "Bool",
            "Result<Int, ParseError>",
            "Result<Bool, ParseError>",
            "",
        ],
        &mut b,
    );
    assert_all("s3_result_cases", b);
}

#[test]
fn probe_s4_real_match_matrix() {
    let mut b = Vec::new();
    let scrutinees = [
        "go(1)",
        "opt_int(true)",
        "gr(1)",
        "parse_res(true)",
        "gw(1)",
        "wrap_v(true)",
        "color_v(true)",
        "gp(1)",
        "gu(1)",
        "gi(1)",
        "gb(1)",
        "Option::Some(gi(1))",
        "Option::Some(gr(1))",
        "Option::None",
        "(go(1))",
        "if flag { go(1) } else { opt_int(false) }",
        "if flag { gi(1) } else { 2 }",
    ];
    let arms_sets = [
        "{ Option::None => { 1 }, Option::Some(v) => { v } }",
        "{ Option::None => { gi(1) }, Option::Some(v) => { v + 1 } }",
        "{ Option::None => { gb(1) }, Option::Some(v) => { v } }",
        "{ None => { 1 }, Some(v) => { v } }",
        "{ Option::None => { 1 }, Option::Some(_) => { 2 } }",
        "{ Option::None => { 1 }, Some(x) => { x } }",
        "{ Option::None => { 1 } }",
        "{ Option::Some(v) => { v } }",
        "{ None => { 1 }, Some(1) => { 2 } }",
        "{ Ok(v) => { v }, Err(_) => { 0 } }",
        "{ Result::Ok(v) => { v + 1 }, Result::Err(e) => { 0 } }",
        "{ Result::Ok(v) => { gb(1) }, Result::Err(e) => { gi(1) } }",
        "{ Result::Ok(v) => { v }, Result::Err(e) => { v } }",
        "{ Wrap::W(v) => { v + gi(1) }, Wrap::U => { gi(1) }, Wrap::B(b) => { gi(1) } }",
        "{ Wrap::W(v) => { v }, Wrap::U => { gb(1) }, Wrap::B(b) => { gi(1) } }",
        "{ Wrap::W(v) => { gu(1) }, Wrap::U => { u() }, Wrap::B(b) => { print(1) } }",
        "{ Color::Red => { 1 }, Color::Green(v) => { v } }",
        "{ Red => { 1 }, Green(v) => { v } }",
        "{ true => { gi(1) }, false => { 2 } }",
        "{ true => { gi(1) }, false => { gb(1) } }",
        "{ 0 => { gi(1) }, _ => { 2 } }",
        "{ 0 => { gi(1) }, _ => { gb(1) } }",
        "{ _ => { gu(1) } }",
        "{ _ => { return gi(1); } }",
        "{ _ => { let v = gi(1); v } }",
        "{ 0 => { let k = gi(1); missing_in_arm }, _ => { 2 } }",
        "{ 0 => { let x = gi(1); let x = 2; x }, _ => { 1 } }",
    ];
    let mut inner_bodies = Vec::new();
    for s in &scrutinees {
        for a in &arms_sets {
            inner_bodies.push(format!("match {s} {a}"));
        }
    }
    for ib in &inner_bodies {
        for sh in [
            "let a = __E__;",
            "return __E__;",
            "print(__E__);",
            "let a = take_int(__E__);",
            "__E__",
        ] {
            let body = if sh.ends_with(';') && !sh.contains("let ") {
                format!("{}\n{}", sh.replace("__E__", ib), tail_for("Int"))
            } else {
                sh.replace("__E__", ib)
            };
            let full_body = if body.ends_with(';') {
                format!("{body}\nreturn 0;")
            } else {
                body.clone()
            };
            run_one(
                &mut b,
                "match_int",
                "fn probe(flag: Bool, n: Int) -> Int",
                "fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> Int",
                &full_body,
            );
            let full_res = if sh.ends_with(';') && !sh.contains("let ") {
                format!("{}\nreturn parse_res(true);", sh.replace("__E__", ib))
            } else if sh.ends_with(';') {
                format!("{}\nreturn parse_res(true);", sh.replace("__E__", ib))
            } else {
                body
            };
            run_one(
                &mut b,
                "match_res",
                "fn probe(flag: Bool, n: Int) -> Result<Int, ParseError>",
                "fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> Result<Int, ParseError>",
                &full_res,
            );
        }
    }
    assert_all("s4_real_match_matrix", b);
}

#[test]
fn probe_s5_conditions_unbridged() {
    let mut b = Vec::new();
    let conds = [
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); true }",
        "{ let k = gi(1); }",
        "if flag { gi(1) } else { true }",
        "if flag { gi(1) } else { gb(1) }",
        "(match gopt(1) { Option::None => { 1 }, Option::Some(v) => { v } })",
        "(match gopt(1) { Option::None => { true }, Option::Some(v) => { v > 0 } })",
        "print(gi(1))",
        "!gi(1)",
        "!gb(1)",
        "gb(1) && gi(1)",
        "gi(1) == true",
    ];
    for c in &conds {
        for tmpl in [
            "if ({c}) {{ print(1); }}",
            "while ({c}) {{ break; }}",
            "if {c} {{ print(1); }}",
            "while {c} {{ break; }}",
        ] {
            let line = tmpl.replace("{c}", c);
            let body = format!("{line}\nreturn 0;");
            run_one(
                &mut b,
                "cond",
                "fn probe(flag: Bool, n: Int) -> Int",
                "fn probe<T: Copy>(t: T, flag: Bool, n: Int) -> Int",
                &body,
            );
        }
    }
    assert_all("s5_conditions_unbridged", b);
}

#[test]
fn probe_s6_discard_forms() {
    let mut b = Vec::new();
    let vals = [
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); u() }",
        "{ let k = gi(1); }",
        "if flag { gi(1) } else { gu(1) }",
        "if flag { gu(1) } else { u() }",
        "(gu(1))",
        "(print(1))",
        "((gu(1)))",
        "if flag { gu(1) } else { print(1) }",
        "match opt_int(true) { Option::None => { 1 }, Option::Some(v) => { gu(1) } }",
    ];
    let shells = [
        "discard __E__;",
        "discard (__E__);",
        "{ discard __E__; }",
        "{ __E__ }",
        "let a = { __E__ };",
        "if flag { __E__ }",
        "if flag { let k = gi(1); __E__ }",
    ];
    let mut bodies = Vec::new();
    for v in &vals {
        for sh in &shells {
            let bs = sh.replace("__E__", v);
            bodies.push(if bs.ends_with(';') {
                format!("{bs}\nprint(1);")
            } else {
                bs
            });
        }
    }
    run_bodies_multi("s6", &bodies, &["Int", ""], &mut b);
    assert_all("s6_discard_forms", b);
}

#[test]
fn probe_s7_expected_fit_operator_and_payload() {
    let mut b = Vec::new();
    let vals = [
        "gi(1) + true",
        "gb(1) && 1",
        "gi(1) == true",
        "gb(1) + 1",
        "(gi(1) + true)",
        "gu(1) + 1",
        "gu(1)",
        "if flag { gi(1) } else { true }",
        "{ let k = gi(1); true }",
    ];
    let shells = [
        "let a = Wrap::B(__E__);",
        "let a = Wrap::W(__E__);",
        "let a = Point(x: __E__, y: 2);",
        "let a = Point(x: 1, y: __E__);",
        "let a = take_int(__E__);",
        "let a = take_bool(__E__);",
        "let a: Int = __E__;",
        "let a: Bool = __E__;",
    ];
    let mut bodies = Vec::new();
    for v in &vals {
        for sh in &shells {
            bodies.push(format!("{}\nprint(1);", sh.replace("__E__", v)));
        }
    }
    run_bodies_multi("s7", &bodies, &["Int"], &mut b);
    assert_all("s7_expected_fit_operator_and_payload", b);
}
