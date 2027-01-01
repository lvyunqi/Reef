//! TEMPORARY exploration probe round 2 (closed unmerged after CI log capture).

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

const P: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "record Flags { on: Bool, n: Int }\n",
    "variant Color { Red, Green(Int) }\n",
    "variant ParseError { InvalidDigit }\n",
    "fn u() {}\nfn truth() -> Bool { true }\nfn one() -> Int { 1 }\n",
    "fn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_pt(p: Point) -> Int { p.x }\n",
    "fn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn parse_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn id<A: Copy>(x: A) -> A { x }\n",
    "fn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\n",
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\n",
    "fn gi<A: Copy>(x: A) -> Int { let k = x; 1 }\n",
    "fn gb<A: Copy>(x: A) -> Bool { let k = x; true }\n",
    "fn gu<A: Copy>(x: A) { let k = x; }\n",
);

fn run_cand(
    rt: &str,
    body_in: &str,
    tail_extra: &str,
    buckets: &mut Vec<(String, usize, Vec<String>)>,
) {
    let retsig = if rt.is_empty() {
        String::new()
    } else {
        format!(" -> {rt}")
    };
    let body_full = if body_in.ends_with(";") {
        format!("{body_in} {tail_extra}")
    } else {
        body_in.to_string()
    };
    let sig_p = format!("fn gen<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int, p: Point){retsig}");
    let gen_src = format!("{P}{sig_p} {{ {body_full} }}\nfn main() {{}}\n");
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
    let mut ok_count = 0usize;
    let mut all_ok = true;
    let mut first_err_code = None;
    let mut all_err_same_code = true;
    let mut details = String::new();
    for (ty_name, tl, ol) in subs {
        let main_body = if rt.is_empty() {
            format!("gen({tl}, {ol}, true, 3, Point(x: 0, y: 0));")
        } else {
            format!(
                "fn sink<C: Copy>(x: C) {{ let k = x; }} sink(gen({tl}, {ol}, true, 3, Point(x: 0, y: 0)));"
            )
        };
        let inst_src = format!("{P}{sig_p} {{ {body_full} }}\nfn main() {{ {main_body} }}\n");
        let ri = check_m2(&inst_src);
        match &ri {
            Ok(()) => {
                ok_count += 1;
                inst_descs.push(format!("{ty_name}=OK"));
                all_err_same_code = false;
            }
            Err(d) => {
                all_ok = false;
                inst_descs.push(format!("{ty_name}={}", d.code));
                if let Some(fc) = first_err_code {
                    if fc != d.code {
                        all_err_same_code = false;
                    }
                } else {
                    first_err_code = Some(d.code);
                }
                if details.len() < 700 {
                    details.push_str(&format!(
                        " [{ty_name}: {} L{}:{} {}]",
                        d.code, d.location.line, d.location.column, d.message
                    ));
                }
            }
        }
    }
    let bkey = match &r_def {
        Err(d) if all_ok => format!(
            "DEF_REJECT_ALL_INST_OK | pre={}@{}:{}",
            d.code, d.location.line, d.location.column
        ),
        Err(d) => {
            if all_err_same_code && ok_count == 0 {
                format!(
                    "BOTH_REJECT_SAME | def={} inst={:?}",
                    d.code, first_err_code
                )
            } else {
                format!(
                    "DEF_REJECT_MIXED | pre={} ok_subs={ok_count} inst={}",
                    d.code,
                    inst_descs.join(",")
                )
            }
        }
        Ok(()) => {
            if all_ok {
                return;
            }
            if all_err_same_code && ok_count == 0 {
                format!("DEF_OK_ALL_INST_FAIL_SAME | inst={:?}", first_err_code)
            } else {
                format!("DEF_OK_MIXED_INST_FAIL | inst={}", inst_descs.join(","))
            }
        }
    };
    let def_s = match &r_def {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{} L{}:{} {} | help={}",
            d.code, d.location.line, d.location.column, d.message, d.help
        ),
    };
    let sample = format!(
        "rt={rt} body={body_full}\n  def: {def_s}\n  inst: {}\n  details:{details}",
        inst_descs.join(",")
    );
    if let Some(b) = buckets.iter_mut().find(|(k, _, _)| *k == bkey) {
        b.1 += 1;
        if b.2.len() < 6 {
            b.2.push(sample);
        }
    } else {
        buckets.push((bkey, 1, vec![sample]));
    }
}

#[test]
fn soundness_sweep_round2_patterns_fields_results_match() {
    let mut buckets: Vec<(String, usize, Vec<String>)> = Vec::new();
    // Part A: exhaustive 2-arm matches on Option<T> with well-typed scrutinee/binding.
    let pats = [("Option::Some(v)", true), ("Option::None", false)];
    let bodies_by_kind = [
        [
            "t",
            "v",
            "o",
            "Option::None",
            "Option::Some(v)",
            "Option::Some(t)",
            "Option::Some(o)",
            "1",
            "true",
            "gu(v)",
            "gu(t)",
            "gu(1)",
            "wrap(v)",
        ],
        [
            "t",
            "n",
            "o",
            "Option::None",
            "Option::Some(t)",
            "Option::Some(1)",
            "Option::Some(o)",
            "1",
            "true",
            "gu(t)",
            "gu(1)",
            "wrap(o)",
        ],
    ];
    let b_tail_a = [
        "t",
        "v",
        "o",
        "Option::None",
        "Option::Some(v)",
        "1",
        "true",
        "gu(v)",
        "gu(t)",
        "parse_res(b)",
    ];
    let b_tail_b = [
        "t",
        "n",
        "o",
        "Option::None",
        "Option::Some(t)",
        "1",
        "true",
        "gu(t)",
        "gu(1)",
    ];
    // Match on Option<T> (o or wrap(t)): Some(v) binds v of type T, None binds nothing
    let a_opts = [
        "t",
        "v",
        "o",
        "Option::None",
        "Option::Some(v)",
        "Option::Some(t)",
        "1",
        "true",
        "wrap(v)",
        "gu(v)",
    ];
    let b_opts = [
        "t",
        "o",
        "Option::None",
        "Option::Some(t)",
        "Option::Some(1)",
        "1",
        "true",
        "gu(t)",
    ];
    for sc in ["o", "wrap(t)"] {
        for a in a_opts {
            for b in b_opts {
                let m = format!(
                    "match {sc} {{ Option::Some(v) => {{ {a} }}, Option::None => {{ {b} }} }}"
                );
                for rt in ["T", "Option<T>", "Int", "Bool"] {
                    run_cand(rt, &m, "t", &mut buckets);
                }
            }
        }
    }
    // Match on Option<Int> (concrete) with arm tails referencing T
    for a in a_opts {
        for b in b_opts {
            let m = format!(
                "match Option::Some(n) {{ Option::Some(v) => {{ {a} }}, Option::None => {{ {b} }} }}"
            );
            for rt in ["T", "Option<T>", "Int"] {
                run_cand(rt, &m, "t", &mut buckets);
            }
        }
    }
    let _ = (pats, bodies_by_kind, b_tail_a, b_tail_b);

    // Part B: field constructor values with symbolic / non-symbolic exprs
    let fv = [
        "t",
        "n",
        "b",
        "p.x",
        "1",
        "Option::None",
        "gu(t)",
        "u()",
        "parse_res(b)",
        "if b { n } else { 2 }",
    ];
    for (sh, rt) in [
        ("Point(x: __V__, y: 2)", "Point"),
        ("Flags(on: __V__, n: 1)", "Int"),
    ] {
        for v in fv {
            let e = sh.replace("__V__", v);
            let fin = if rt == "Point" { "p" } else { "n" };
            run_cand(
                rt,
                &format!("let q = {e}; {fin}"),
                "return t;",
                &mut buckets,
            );
            run_cand("Point", &e, "p", &mut buckets);
            run_cand(
                "Int",
                &format!("let q: Point = {e}; q.x"),
                "return q.x;",
                &mut buckets,
            );
        }
    }

    // Part C: Result positions
    let r_exprs = [
        "parse_res(b)",
        "parse_bool(b)",
        "Result::Ok(t)",
        "Result::Ok(1)",
        "t",
        "1",
        "return t;",
        "{ return t; }",
    ];
    for rt in ["Result<Int, ParseError>", "T"] {
        for e in r_exprs {
            run_cand(rt, e, "return parse_res(true);", &mut buckets);
            run_cand(
                rt,
                &format!("return {e};"),
                "return parse_res(true);",
                &mut buckets,
            );
        }
        for inner in ["parse_res(b)", "1", "t"] {
            run_cand(
                rt,
                &format!("id({inner})?"),
                "return parse_res(true);",
                &mut buckets,
            );
        }
    }

    // Part D: conditions and statement forms
    let conds = ["b", "truth()", "gb(t)", "gb(1)", "t", "missing_c"];
    for c in conds {
        run_cand("T", &format!("while {c} {{ break; }} t"), "t", &mut buckets);
        run_cand(
            "T",
            &format!("if {c} {{ return t; }} else {{ t }}"),
            "t",
            &mut buckets,
        );
        run_cand(
            "Option<T>",
            &format!("if {c} {{ Option::None }} else {{ o }}"),
            "o",
            &mut buckets,
        );
    }
    let stmt_bodies = ["gu(t);", "gu(1);", "u();", "drop_t(t);"];
    for sb in stmt_bodies {
        if sb.starts_with("drop") {
            continue;
        }
        run_cand("T", sb, "t", &mut buckets);
        run_cand("T", sb, "return t;", &mut buckets);
        run_cand("Int", sb, "n", &mut buckets);
    }

    buckets.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = format!("SWEEP2 non_all_green_buckets={}\n", buckets.len());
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
    panic!("SWEEP2_RESULTS_BEGIN\n{out}\nSWEEP2_RESULTS_END");
}
