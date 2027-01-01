//! TEMPORARY exploration probe (NOT for merge into main).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn prelude() -> &'static str {
    "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nvariant ParseError { InvalidDigit }\nfn u() {}\nfn uunit() {}\nfn one() -> Int { 1 }\nfn truth() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_pt(p: Point) -> Int { p.x }\nfn take_opt_i(o: Option<Int>) -> Int { 1 }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\nfn res_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) } }\nfn opt_pt(b: Bool) -> Option<Point> { if b { Option::Some(Point(x: 1, y: 2)) } else { Option::None } }\nfn id<A: Copy>(x: A) -> A { x }\nfn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\nfn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\nfn gi<A: Copy>(x: A) -> Int { 1 }\nfn gu<A: Copy>(x: A) {}\n"
}

fn describe(r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => {
            let leak = d.message.contains("__mono_") || d.help.contains("__mono_");
            format!(
                "{}@{}:{}{}",
                d.code,
                d.location.line,
                d.location.column,
                if leak { "!MONO!" } else { "" }
            )
        }
    }
}

fn full_msg(_src: &str, r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{} L{}:{} | {} | help={}",
            d.code, d.location.line, d.location.column, d.message, d.help
        ),
    }
}

fn check_candidate(rt: &str, body: &str, buckets: &mut Vec<(String, usize, Vec<String>)>) {
    let p = prelude();
    let retsig = if rt.is_empty() {
        String::new()
    } else {
        format!(" -> {rt}")
    };
    let tail = match rt {
        "Int" => "return 1;",
        "Bool" => "return true;",
        "T" => "return t;",
        "Option<T>" => "return Option::Some(t);",
        "Option<Int>" => "return Option::Some(1);",
        _ => "return;",
    };
    let body_full = if body.ends_with(';') {
        format!("{body} {tail}")
    } else {
        body.to_string()
    };
    let gen_src = format!(
        "{p}fn gen<T: Copy>(t: T, o: Option<T>, b: Bool){retsig} {{ {body_full} }}\nfn main() {{}}\n"
    );
    let r_def = check_m2(&gen_src);

    let subs = [
        ("Int", "7", "Option::Some(8)"),
        ("Bool", "true", "Option::Some(false)"),
        (
            "Point",
            "Point(x: 1, y: 2)",
            "Option::Some(Point(x: 3, y: 4))",
        ),
        ("Color", "Color::Red", "Option::Some(Color::Green(1))"),
        (
            "Option<Int>",
            "Option::Some(5)",
            "Option::Some(Option::Some(6))",
        ),
    ];
    let mut inst_descs = Vec::new();
    let mut ok_types = Vec::new();
    let mut all_ok = true;
    let mut first_err_code = None;
    let mut all_err_same_code = true;
    let mut details = String::new();
    for (ty_name, tl, ol) in subs {
        let inst_src = format!(
            "{p}fn gen<T: Copy>(t: T, o: Option<T>, b: Bool){retsig} {{ {body_full} }}\nfn main() {{ let r = gen({tl}, {ol}, true); discard r; }}\n"
        );
        let ri = check_m2(&inst_src);
        if ri.is_ok() {
            ok_types.push(ty_name);
        } else {
            all_ok = false;
        }
        match &ri {
            Ok(()) => {
                inst_descs.push(format!("{ty_name}=OK"));
                all_err_same_code = false;
            }
            Err(d) => {
                inst_descs.push(format!("{ty_name}={}", d.code));
                if let Some(fc) = first_err_code {
                    if fc != d.code {
                        all_err_same_code = false;
                    }
                } else {
                    first_err_code = Some(d.code);
                }
            }
        }
        if ri.is_err() && details.len() < 600 {
            details.push_str(&format!(" [{ty_name}: {}]", full_msg(&inst_src, &ri)));
        }
    }

    let bucket_key = match &r_def {
        Err(d) if all_ok => format!(
            "DEF_REJECT_ALL_INST_OK | pre={}@{}:{}",
            d.code, d.location.line, d.location.column
        ),
        Err(d) => {
            if all_err_same_code && !all_ok && ok_types.is_empty() {
                format!(
                    "BOTH_REJECT_SAME | def={} inst={:?}",
                    d.code, first_err_code
                )
            } else {
                format!(
                    "DEF_REJECT_MIXED_INST | pre={}@{}:{} ok_subs={ok_types:?} inst={}",
                    d.code,
                    d.location.line,
                    d.location.column,
                    inst_descs.join(",")
                )
            }
        }
        Ok(()) => {
            if all_ok {
                return;
            }
            if all_err_same_code && ok_types.is_empty() {
                format!("DEF_OK_ALL_INST_FAIL_SAME | inst_code={:?}", first_err_code)
            } else {
                format!("DEF_OK_MIXED_INST_FAIL | inst={}", inst_descs.join(","))
            }
        }
    };

    let sample = format!(
        "rt={rt} body={body}\n  def: {}\n  inst: {}\n  details:{}",
        describe(&r_def),
        inst_descs.join(","),
        details
    );
    if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == bucket_key) {
        b.1 += 1;
        if b.2.len() < 5 {
            b.2.push(sample);
        }
    } else {
        buckets.push((bucket_key, 1, vec![sample]));
    }
}

#[test]
fn soundness_and_completeness_sweep_round1() {
    let mut cases: Vec<(&str, String)> = Vec::new();
    let exprs = [
        "t",
        "o",
        "b",
        "1",
        "true",
        "Option::None",
        "Option::Some(t)",
        "Option::Some(o)",
        "Option::Some(Option::None)",
        "Option::Some(1)",
        "id(t)",
        "id(o)",
        "id(1)",
        "wrap(t)",
        "wrap(o)",
        "unopt(o, t)",
        "unopt(Option::None, t)",
        "unopt(Option::Some(t), t)",
        "gu(t)",
        "gu(1)",
        "gi(t)",
        "gi(1)",
        "take_int(1)",
        "u()",
        "print(1)",
        "parse_res(b)",
        "{ return t; }",
        "{ let k = t; k }",
        "{ let k: T = t; k }",
        "{ let k: Int = 1; t }",
        "if b { t } else { t }",
        "if b { t } else { return t; }",
        "if b { Option::None } else { o }",
        "if b { 1 } else { 2 }",
        "(t)",
        "(Option::None)",
        "(gu(t))",
        "(u())",
    ];

    for rt in ["T", "Option<T>", "Int", "Bool", "Option<Int>", ""] {
        for e in &exprs {
            cases.push((rt, e.to_string()));
            cases.push((rt, format!("return {e};")));
        }
    }

    for init in &exprs {
        for ann in ["T", "Option<T>", "Int", "Bool", "Option<Int>", "Point"] {
            cases.push(("T", format!("let v: {ann} = {init}; v")));
        }
        cases.push(("T", format!("let v = {init}; t")));
        cases.push(("T", format!("let v = {init}; v")));
        cases.push(("Int", format!("let v = {init}; take_int(v)")));
        cases.push(("T", format!("let mut v: T = t; v = {init}; v")));
    }

    let outer_args = [
        "id(__A__)",
        "wrap(__A__)",
        "unopt(__A__, t)",
        "unopt(o, __A__)",
        "gu(__A__)",
        "gi(__A__)",
        "take_int(__A__)",
        "take_bool(__A__)",
        "take_opt_i(__A__)",
    ];
    let inner_args = [
        "t",
        "o",
        "1",
        "true",
        "Option::None",
        "Option::Some(t)",
        "Option::Some(1)",
        "parse_res(b)",
        "gu(t)",
        "u()",
        "missing_xyz",
        "missing_fn(1)",
        "u().x",
        "gi(1)?",
        "if b { t } else { t }",
        "{ let k = t; k }",
        "{ let k: Int = 1; k }",
        "(t)",
        "(Option::None)",
        "print(1)",
        "truth()",
        "one()",
    ];
    for shell in &outer_args {
        for a in &inner_args {
            let e = shell.replace("__A__", a);
            cases.push(("T", e.clone()));
            cases.push(("Option<T>", e.clone()));
            cases.push(("Int", format!("let v = {e}; t")));
        }
    }

    let branch_forms = [
        "if b { __A__ } else { __B__ }",
        "match o { Option::Some(v) => { __A__ }, Option::None => { __B__ } }",
        "{ __A__ }",
        "if b { let x: Int = 1; __A__ } else { __B__ }",
    ];
    let bf_a = [
        "t",
        "o",
        "Option::None",
        "Option::Some(t)",
        "1",
        "return t; t",
        "gu(t)",
        "{ t }",
        "let z: T = t; z",
    ];
    let bf_b = [
        "t",
        "o",
        "Option::None",
        "1",
        "Option::Some(t)",
        "return t; t",
        "u()",
    ];
    for bf in &branch_forms {
        for a in &bf_a {
            for b in &bf_b {
                let e = bf.replace("__A__", a).replace("__B__", b);
                for rt in ["T", "Option<T>", "Int"] {
                    cases.push((rt, e.clone()));
                }
            }
        }
    }

    let mut buckets: Vec<(String, usize, Vec<String>)> = Vec::new();
    for (rt, body) in &cases {
        check_candidate(rt, body, &mut buckets);
    }

    buckets.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = format!(
        "SWEEP1 total_cases={} non_all_green_buckets={}\n",
        cases.len(),
        buckets.len()
    );
    for (k, cnt, items) in &buckets {
        if k.starts_with("BOTH_REJECT_SAME") {
            continue;
        }
        out.push_str(&format!("=== BUCKET {k} count={cnt} ===\n"));
        for it in items {
            out.push_str(it);
            out.push('\n');
        }
    }
    panic!("SWEEP1_RESULTS_BEGIN\n{out}\nSWEEP1_RESULTS_END");
}
