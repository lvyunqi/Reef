//! Temporary differential probe for shared-rule parity between template
//! precheck (non-PlainBridge paths) and the ordinary checker.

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
variant OtherErr { Oops }
fn u() {}
fn one() -> Int { 1 }
fn flag_fn() -> Bool { true }
fn pt_fn() -> Point { Point(x: 1, y: 2) }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;

const GEN_DECLS: &str = r#"fn gi<T: Copy>(x: T) -> Int { let k = x; 1 }
fn gb<T: Copy>(x: T) -> Bool { let k = x; true }
fn gu<T: Copy>(x: T) { let k = x; }
fn gp<T: Copy>(x: T) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc<T: Copy>(x: T) -> Color { let k = x; Color::Green(1) }
fn go<T: Copy>(x: T) -> Option<Int> { let k = x; Option::Some(1) }
fn gr<T: Copy>(x: T) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g<T: Copy>(v: T, n: Int) -> Int { let k = v; n }
fn tbool_g<T: Copy>(v: T, b: Bool) -> Bool { let k = v; b }
"#;

const PLAIN_DECLS: &str = r#"fn gi(x: Int) -> Int { let k = x; 1 }
fn gb(x: Int) -> Bool { let k = x; true }
fn gu(x: Int) { let k = x; }
fn gp(x: Int) -> Point { let k = x; Point(x: 1, y: 2) }
fn gc(x: Int) -> Color { let k = x; Color::Green(1) }
fn go(x: Int) -> Option<Int> { let k = x; Option::Some(1) }
fn gr(x: Int) -> Result<Int, ParseError> { let k = x; parse_res(true) }
fn tint_g(v: Int, n: Int) -> Int { let k = v; n }
fn tbool_g(v: Int, b: Bool) -> Bool { let k = v; b }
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

fn sources_for(body: &str, ret: &str) -> (String, String) {
    let plain_src = format!(
        "{COMMON}{PLAIN_DECLS}fn probe(flag: Bool, n: Int, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{COMMON}{GEN_DECLS}fn probe<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> {ret} {{\n{body}\n}}\nfn main() {{}}\n"
    );
    (plain_src, gen_src)
}

fn run_bodies(label: &str, bodies: &[String], ret: &str) -> Vec<String> {
    let mut buckets: Vec<(String, Vec<String>)> = Vec::new();
    for body in bodies {
        let (plain_src, gen_src) = sources_for(body, ret);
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
                dp.as_ref().map_or("OK", |d| d.code.as_str()),
                dg.as_ref().map_or("OK", |d| d.code.as_str())
            );
            let entry = format!(
                "{label} | {body}\n  P: {}\n  G: {}",
                fmt_diag(&plain_src, dp.as_ref()),
                fmt_diag(&gen_src, dg.as_ref())
            );
            if let Some((_, v)) = buckets.iter_mut().find(|(k, _)| k == &key) {
                v.push(entry);
            } else {
                buckets.push((key, vec![entry]));
            }
        }
    }
    let mut out = Vec::new();
    for (key, items) in buckets {
        out.push(format!("BUCKET {key} count={}", items.len()));
        for it in items.iter().take(4) {
            out.push(it.clone());
        }
    }
    out
}

fn assert_all(label: &str, groups: Vec<(String, Vec<String>, usize)>) {
    let total_cases: usize = groups.iter().map(|g| g.2).sum();
    let mut total_bad = 0usize;
    let mut out = String::new();
    for (name, bad, n) in &groups {
        let real_bad = bad.iter().filter(|b| !b.starts_with("BUCKET ")).count();
        total_bad += real_bad;
        out.push_str(&format!(
            "\n=== {name}: {} lines / {} cases ===\n",
            bad.len(),
            n
        ));
        for b in bad {
            out.push_str(b);
            out.push('\n');
        }
    }
    assert!(
        total_bad == 0,
        "{label}: {total_bad} sample entries out of {total_cases}:{out}"
    );
}
fn shells_for_e() -> Vec<&'static str> {
    vec![
        "let a = E;",
        "let a: Int = E;",
        "let a: Bool = E;",
        "let a: Point = E;",
        "return E;",
        "print(E);",
        "discard E;",
        "if E { return 1; }",
        "while E { break; }",
        "let a = tint_g(1, E);",
        "let a = tbool_g(1, E);",
        "let a = take_int(E);",
        "{ E }\nprint(1);",
        "if flag { E }\nprint(1);",
        "if flag { E } else { print(1); }\nprint(1);",
        "let a = E + 1;",
        "let a = E == 1;",
    ]
}

#[test]
fn probe_field_projection_matrix() {
    let bases = [
        "gp(1)",
        "(gp(1))",
        "gu(1)",
        "gi(1)",
        "gb(1)",
        "go(1)",
        "gc(1)",
        "gr(1)",
        "if flag { p } else { gp(1) }",
        "if flag { 1 } else { gi(1) }",
        "if flag { true } else { gb(1) }",
        "{ let k = gi(1); p }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); if flag { 1 } else { 2 } }",
        "{ let k = gi(1); gp(1) }",
        "(if flag { gp(1) } else { p }).x",
        "match n { 0 => p, _ => gp(1) }",
        "match gb(1) { true => p, false => gp(1) }",
        "match n { 0 => 1, _ => gi(1) }",
        "p",
    ];
    let mut exprs = Vec::new();
    for b in bases {
        for f in ["x", "y", "missing_f"] {
            exprs.push(format!("{b}.{f}"));
            exprs.push(format!("({b}).{f}"));
        }
    }
    let mut groups = Vec::new();
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in shells_for_e() {
            bodies.push(sh.replace('E', e));
        }
    }
    groups.push((
        "field_shells".to_string(),
        run_bodies("field", &bodies, "Int"),
        bodies.len(),
    ));
    let mut tail_bodies = Vec::new();
    for e in &exprs {
        tail_bodies.push(e.clone());
        tail_bodies.push(format!("({e})"));
    }
    groups.push((
        "field_tail".to_string(),
        run_bodies("field_tail", &tail_bodies, "Int"),
        tail_bodies.len(),
    ));
    assert_all("probe_field", groups);
}

#[test]
fn probe_let_init_matrix() {
    let inits = [
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "gu(1)",
        "print(gi(1))",
        "(print(gi(1)))",
        "if flag { gb(1) } else { false }",
        "{ let k = gi(1); true }",
        "go(1)",
        "gc(1)",
        "gr(1)",
        "gb(1) == true",
        "tbool_g(1, 1 == 1)",
    ];
    let typs = ["Int", "Bool", "Point", "Option<Int>"];
    let uses = [
        "",
        "\nif a { print(1); }",
        "\nlet z = a + 1;",
        "\nif a { print(1); }\nlet z = a + 1;",
        "\na = true;",
        "\na = 2;",
    ];
    let mut bodies = Vec::new();
    for init in inits {
        for ty in typs {
            for u in uses {
                let mut_kw = if u.contains("a =") { "mut " } else { "" };
                bodies.push(format!("let {mut_kw}a: {ty} = {init};{u}\nreturn 0;"));
            }
        }
    }
    let mut groups = Vec::new();
    groups.push((
        "let_init".to_string(),
        run_bodies("let_init", &bodies, "Int"),
        bodies.len(),
    ));
    let mut ubodies = Vec::new();
    for init in inits {
        for u in uses {
            let mut_kw = if u.contains("a =") { "mut " } else { "" };
            ubodies.push(format!("let {mut_kw}a = {init};{u}\nreturn 0;"));
        }
    }
    groups.push((
        "let_unannot".to_string(),
        run_bodies("let_unannot", &ubodies, "Int"),
        ubodies.len(),
    ));
    assert_all("probe_let_init", groups);
}

#[test]
fn probe_case_construct_matrix() {
    let payloads = [
        "gu(1)",
        "gb(1)",
        "gi(1)",
        "gp(1)",
        "print(gi(1))",
        "if flag { gu(1) } else { u() }",
        "if flag { gb(1) } else { false }",
        "Point(x: gi(1), y: 2)",
        "Point(x: gb(1), y: gi(1))",
        "Point(x: gu(1), y: 1)",
        "Option::Some(gu(1))",
        "Option::Some(gi(1))",
    ];
    let mut exprs = Vec::new();
    for p in payloads {
        exprs.push(format!("Color::Green({p})"));
        exprs.push(format!("Color::Green(({p}))"));
        exprs.push(format!("Option::Some({p})"));
        exprs.push(format!("Option::Some(({p}))"));
        exprs.push(format!("Result::Ok({p})"));
        exprs.push(format!("Result::Err({p})"));
    }
    for h in [
        "Color",
        "Color::Red(1)",
        "Color::Green",
        "Color::Nope(1)",
        "Missing::Red(1)",
        "Missing(1)",
        "Option::Bogus(1)",
        "Result::Bogus(1)",
        "if flag { Option::None } else { go(1) }",
        "if flag { Color::Red } else { Color::Red }",
        "gp(1)",
        "Point(x: 1)",
        "Point(y: 1, x: 1)",
        "Point(x: 1, x: 2)",
        "Point(z: 1, y: 2)",
    ] {
        exprs.push(h.to_string());
    }
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a: Option<Int> = E;",
        "let a: Option<Bool> = E;",
        "let a: Color = E;",
        "print(E);",
        "let a = tint_g(1, E);",
        "return E;",
        "discard E;",
        "{ E }\nprint(1);",
    ];
    let mut bodies = Vec::new();
    for e in &exprs {
        for sh in shells {
            bodies.push(sh.replace('E', e));
        }
    }
    let groups = vec![
        (
            "case_int_ret".to_string(),
            run_bodies("case", &bodies, "Int"),
            bodies.len(),
        ),
        (
            "case_res_ret".to_string(),
            run_bodies("case", &bodies, "Result<Int, ParseError>"),
            bodies.len(),
        ),
    ];
    assert_all("probe_case", groups);
}

#[test]
fn probe_propagate_matrix() {
    let inners = [
        "gi(1)",
        "gb(1)",
        "gu(1)",
        "gp(1)",
        "go(1)",
        "gr(1)",
        "parse_res(true)",
        "if flag { gr(1) } else { parse_res(false) }",
        "if flag { gi(1) } else { 2 }",
        "{ let k = gi(1); gr(1) }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); return parse_res(true); }",
        "{ let k = gi(1); return Result::Ok(1); }",
        "(gi(1))",
        "(gr(1))",
        "missing_q",
    ];
    let shells = [
        "let a = E;",
        "let a: Int = E;",
        "let a: Bool = E;",
        "let a: Point = E;",
        "return E;",
        "print(E);",
        "discard E;",
        "let a = tint_g(1, E);",
        "{ E }\nprint(1);",
    ];
    let mut bodies = Vec::new();
    for i in inners {
        for e in [format!("{i}?"), format!("({i})?"), format!("({i}?)")] {
            for sh in shells {
                bodies.push(sh.replace('E', &e));
            }
            bodies.push(e);
        }
    }
    let mut groups = Vec::new();
    for ret in [
        "Int",
        "Result<Int, ParseError>",
        "Result<Bool, ParseError>",
        "Bool",
    ] {
        groups.push((
            format!("prop_{ret}"),
            run_bodies("prop", &bodies, ret),
            bodies.len(),
        ));
    }
    assert_all("probe_propagate", groups);
}

#[test]
fn probe_branch_match_matrix() {
    let exprs = [
        "if flag { 1 } else { gi(1) }",
        "if flag { gb(1) } else { true }",
        "if flag { true } else { gb(1) }",
        "if flag { gi(1) }",
        "if flag { print(gi(1)) } else { print(2) }",
        "if flag { gu(1) } else { u() }",
        "{ let k = gi(1); 1 }",
        "{ let k = gi(1); }",
        "{ return gi(1); }",
        "match gb(1) { true => 1, false => gi(1) }",
        "match gi(1) { 0 => true, _ => gb(1) }",
        "match gi(1) { 0 => 1, 0 => gi(1), _ => 2 }",
        "match gp(1) { _ => gi(1) }",
        "match gu(1) { _ => gi(1) }",
        "match gr(1) { _ => gi(1) }",
        "match gi(1) { true => 1, _ => 2 }",
        "match gb(1) { 0 => 1, _ => 2 }",
        "match gb(1) { true => 1 }",
        "match gb(1) { true => 1, true => gi(1), false => 0 }",
        "match go(1) { Option::None => 1, Option::Some(v) => v }",
        "match go(1) { Option::None => gi(1), Option::Some(v) => v }",
        "match go(1) { Option::None => 1 }",
        "match go(1) { None => 1, Some(x) => x }",
    ];
    let mut bodies = Vec::new();
    for e in exprs {
        for sh in shells_for_e() {
            bodies.push(sh.replace('E', e));
        }
        bodies.push(format!("let a = take_int({e});"));
        bodies.push(format!("let a = take_bool({e});"));
        bodies.push(format!("match {e} {{ 0 => 1, _ => 2 }}"));
        bodies.push(format!("match {e} {{ true => 1, false => 2 }}"));
        bodies.push(format!(
            "match {e} {{ Option::None => 1, Option::Some(x) => x }}"
        ));
        bodies.push(e.to_string());
    }
    let groups = vec![
        (
            "branch_int_ret".to_string(),
            run_bodies("branch", &bodies, "Int"),
            bodies.len(),
        ),
        (
            "branch_bool_ret".to_string(),
            run_bodies("branch", &bodies, "Bool"),
            bodies.len(),
        ),
    ];
    assert_all("probe_branch", groups);
}
