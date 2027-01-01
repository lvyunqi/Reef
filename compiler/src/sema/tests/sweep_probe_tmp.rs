//! TEMPORARY exploration probe round 7 (closed unmerged after CI log capture).
//! Result exit / ? propagation / match coverage / short-circuit and Condition
//! positions combined with symbolic T values.

use std::collections::HashMap;

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn subst_t_word(src: &str, repl: &str) -> String {
    let bytes = src.as_bytes();
    let rb = repl.as_bytes();
    let mut out = Vec::with_capacity(src.len() + 16);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'T'
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            && (i + 1 == bytes.len()
                || !(bytes[i + 1].is_ascii_alphanumeric() || bytes[i + 1] == b'_'))
        {
            out.extend_from_slice(rb);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).expect("utf8 preserved")
}

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "variant Color { Red, Green(Int), Blue(Bool) }\n",
    "variant ParseError { InvalidDigit, Overflow }\n",
    "fn u() {}\n",
    "fn truth() -> Bool { true }\n",
    "fn one() -> Int { 1 }\n",
    "fn take_int(x: Int) -> Int { x }\n",
    "fn take_bool(b: Bool) -> Bool { b }\n",
    "fn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn parse_other(b: Bool) -> Result<Int, Color> { if b { Result::Ok(1) } else { Result::Err(Color::Red) } }\n",
    "fn res_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn id<A: Copy>(x: A) -> A { x }\n",
    "fn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\n",
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\n",
    "fn gu<A: Copy>(x: A) { let k = x; }\n",
    "fn gi<A: Copy>(x: A) -> Int { let k = x; 1 }\n",
);

const SUBS: [(&str, &str); 5] = [
    ("Int", "Int"),
    ("Bool", "Bool"),
    ("Point", "Point"),
    ("Color", "Color"),
    ("Option<Int>", "Option<Int>"),
];

const REAL_CALLS: [(&str, &str, &str); 5] = [
    ("Int", "1", "Option::Some(1)"),
    ("Bool", "true", "Option::Some(true)"),
    (
        "Point",
        "Point(x: 1, y: 2)",
        "Option::Some(Point(x: 1, y: 2))",
    ),
    ("Color", "Color::Green(1)", "Option::Some(Color::Green(1))"),
    (
        "Option<Int>",
        "Option::Some(1)",
        "Option::Some(Option::Some(1))",
    ),
];

struct Sweep {
    buckets: Vec<(String, usize, Vec<String>)>,
    cache: HashMap<String, Result<(), String>>,
    total: usize,
    parse_fails: usize,
}

impl Sweep {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            cache: HashMap::new(),
            total: 0,
            parse_fails: 0,
        }
    }

    fn cached(&mut self, src: &str) -> Result<(), String> {
        if let Some(r) = self.cache.get(src) {
            return r.clone();
        }
        let r = check_m2(src)
            .map_err(|d| format!("{}@{}:{}", d.code, d.location.line, d.location.column));
        self.cache.insert(src.to_string(), r.clone());
        r
    }

    fn push(&mut self, bkey: &str, sample: String) {
        if let Some(b) = self.buckets.iter_mut().find(|(k, _, _)| k == bkey) {
            b.1 += 1;
            if b.2.len() < 5 {
                b.2.push(sample);
            }
        } else {
            self.buckets.push((bkey.to_string(), 1, vec![sample]));
        }
    }

    fn run(&mut self, tag: &str, rt: &str, body: &str) {
        self.total += 1;
        let retsig = if rt.is_empty() {
            String::new()
        } else {
            format!(" -> {rt}")
        };
        let def_sig = format!(
            "fn gen<T: Copy>(t: T, o: Option<T>, c: Color, p: Point, b: Bool, n: Int){retsig}"
        );
        let plain_sig =
            format!("fn gen(t: T, o: Option<T>, c: Color, p: Point, b: Bool, n: Int){retsig}");
        let inst_src = format!("{PRE}{def_sig} {{ {body} }}\nfn main() {{}}\n");
        let def_r = self.cached(&inst_src);
        if let Err(e) = &def_r
            && e.starts_with("E02")
        {
            self.parse_fails += 1;
            self.push(
                &format!("PARSE_FAIL tag={tag}"),
                format!("body={body} err={e}"),
            );
            return;
        }

        let mut p_ok = 0usize;
        let mut p_codes = Vec::new();
        for (label, rep) in SUBS {
            let pf = subst_t_word(&format!("{plain_sig} {{ {body} }}"), rep);
            match self.cached(&format!("{PRE}{pf}\nfn main() {{}}\n")) {
                Ok(()) => {
                    p_ok += 1;
                    p_codes.push(format!("{label}=OK"));
                }
                Err(s) => {
                    p_codes.push(format!(
                        "{label}={}",
                        s.split('@').next().unwrap_or(s.as_str())
                    ));
                }
            }
        }

        let mut ri_ok = 0usize;
        let mut ri_codes = Vec::new();
        for (label, ct, co) in REAL_CALLS {
            let call = if rt.is_empty() {
                format!("gen({ct}, {co}, Color::Green(1), Point(x: 2, y: 3), true, 4); print(1);")
            } else if rt.starts_with("Result") {
                // Consume Result in main via match so main itself never stores/discards a Result.
                format!(
                    "match gen({ct}, {co}, Color::Green(1), Point(x: 2, y: 3), true, 4) {{ Result::Ok(v) => {{ print(1); }}, Result::Err(e) => {{ print(2); }} }}"
                )
            } else {
                format!("discard gen({ct}, {co}, Color::Green(1), Point(x: 2, y: 3), true, 4);")
            };
            let isrc = format!("{PRE}{def_sig} {{ {body} }}\nfn main() {{ {call} }}\n");
            match self.cached(&isrc) {
                Ok(()) => {
                    ri_ok += 1;
                    ri_codes.push(format!("{label}=OK"));
                }
                Err(s) => {
                    ri_codes.push(format!(
                        "{label}={}",
                        s.split('@').next().unwrap_or(s.as_str())
                    ));
                }
            }
        }

        let def_code = match &def_r {
            Ok(()) => "OK".to_string(),
            Err(s) => s.split('@').next().unwrap_or(s.as_str()).to_string(),
        };
        let first_p = p_codes[0].split('=').nth(1).unwrap_or("?").to_string();
        let p_all_same = p_codes
            .iter()
            .all(|s| s.split('=').nth(1) == Some(first_p.as_str()));
        let first_r = ri_codes[0].split('=').nth(1).unwrap_or("?").to_string();
        let r_all_same = ri_codes
            .iter()
            .all(|s| s.split('=').nth(1) == Some(first_r.as_str()));

        if def_r.is_err() && p_ok == 5 {
            self.push(
                &format!("B1_DEF_REJECT_PLAIN_ALL_OK tag={tag} def={def_code}"),
                format!("rt={rt} body={body} p={p_codes:?}"),
            );
        }
        if def_r.is_err() && ri_ok == 5 {
            self.push(
                &format!("B2_DEF_REJECT_REAL_ALL_OK tag={tag} def={def_code}"),
                format!("rt={rt} body={body} ri={ri_codes:?}"),
            );
        }
        if def_r.is_ok()
            && p_ok == 0
            && p_all_same
            && !matches!(first_p.as_str(), "E1137" | "E1138" | "E1139")
        {
            self.push(
                &format!("A1_PRECHECK_MISS_PLAIN_ALL_FAIL({first_p}) tag={tag}"),
                format!("rt={rt} body={body}"),
            );
        }
        if def_r.is_ok()
            && ri_ok == 0
            && r_all_same
            && !matches!(first_r.as_str(), "E1137" | "E1138" | "E1139")
        {
            self.push(
                &format!("A2_PRECHECK_MISS_REAL_ALL_FAIL({first_r}) tag={tag}"),
                format!("rt={rt} body={body} ri={ri_codes:?}"),
            );
        }
        // Also check B_DEF_REJECT where >=2 distinct non-Option substitutions pass plain Checker.
        if def_r.is_err() {
            let non_opt_ok = p_codes
                .iter()
                .filter(|s| !s.starts_with("Option<Int>=") && s.ends_with("=OK"))
                .count();
            if non_opt_ok >= 2 {
                self.push(
                    &format!("B3_DEF_REJECT_MULTI_PLAIN_OK tag={tag} def={def_code}"),
                    format!("rt={rt} body={body} p={p_codes:?}"),
                );
            }
        }
    }
}

#[test]
fn soundness_sweep_round7_results_question_match_coverage() {
    let mut sw = Sweep::new();

    // 1. Result forwarding, store, discard, consume across return/tail/let/statement positions.
    for e in [
        "parse_res(b)",
        "parse_res(b)?",
        "parse_other(b)",
        "parse_other(b)?",
        "res_bool(b)?",
        "parse_res(true)?",
        "Result::Ok(1)",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Ok(t)",
        "if b { Result::Ok(1) } else { parse_res(false) }",
        "{ let x = 1; parse_res(b) }",
        "match b { true => { parse_res(b) }, false => { Result::Ok(n) }, }",
        "id(parse_res(b))",
        "id(t)?",
        "1?",
        "o?",
        "parse_res(o)?",
        "unopt(o, t)?",
        "wrap(t)?",
    ] {
        for rt in [
            "Result<Int, ParseError>",
            "Result<Bool, ParseError>",
            "Result<Int, Color>",
            "T",
            "Option<T>",
            "",
        ] {
            sw.run("res_tail", rt, e);
            sw.run("res_return", rt, &format!("return {e}; t"));
        }
        for stmt in [
            &format!("let x = {e}; t"),
            &format!("let x: Int = {e}; t"),
            &format!("let x: Option<T> = {e}; t"),
            &format!("print({e}); t"),
            &format!("discard {e}; t"),
            &format!("{e}; t"),
            &format!("if b {{ discard {e}; }} t"),
            &format!("while b {{ discard {e}; break; }} t"),
        ] {
            sw.run("res_stmt", "T", stmt);
        }
    }

    // 2. Short-circuit and boolean condition positions with T, Option<T>, Result, unit.
    for cond in [
        "b && b",
        "b || b",
        "b && truth()",
        "truth() || b",
        "t && b",
        "b && t",
        "t || b",
        "o && b",
        "b && o",
        "parse_res(b) && b",
        "b && parse_res(b)",
        "if b { true } else { b }",
        "if b { b } else { true }",
        "(b) && (b)",
        "!b",
        "!t",
        "!o",
        "!1",
    ] {
        for body in [
            &format!("if {cond} {{ t }} else {{ t }}"),
            &format!("while {cond} {{ break; }} t"),
            &format!("let x = {cond}; t"),
            &format!("let x: Bool = {cond}; t"),
            &format!("return {cond};"),
            &format!("id({cond})"),
        ] {
            let body_owned = body.clone();
            sw.run("cond_pos", "T", &body_owned);
        }
    }

    // 3. Match coverage on user variants, Bool, Int with diverse patterns and arm bodies.
    for arms in [
        "Color::Red => { t }, Color::Green(v) => { t },",
        "Color::Red => { t }, Color::Green(v) => { t }, Color::Blue(w) => { t }, _ => { t },",
        "Color::Red => { t }, Color::Green(v) => { t }, Color::Blue(w) => { t }, Color::Red => { t },",
        "Color::Red => { t }, _ => { t }, _ => { t },",
        "_ => { t }, Color::Red => { t }, Color::Green(v) => { t }, Color::Blue(w) => { t },",
        "1 => { t }, 2 => { t },",
        "1 => { t }, _ => { t }, 2 => { t },",
        "true => { t },",
        "true => { t }, false => { t },",
        "true => { t }, _ => { t },",
        "Option::Some(v) => { t },",
        "Option::None => { t },",
        "Option::Some(t) => { t }, Option::None => { t },",
        "Option::Some(v) => { let v = 1; t }, Option::None => { t },",
        "Option::Some(v) => { { let v = t; v } }, Option::None => { t },",
        "ParseError::InvalidDigit => { t }, ParseError::Overflow => { t },",
    ] {
        for scr in [
            "c",
            "n",
            "b",
            "o",
            "t",
            "p",
            "parse_res(b)",
            "Option::Some(1)",
        ] {
            let m = format!("match {scr} {{ {arms} }}");
            sw.run("match_cov", "T", &format!("let q = {m}; t"));
            sw.run("match_cov_arg", "T", &format!("let q = id({m}); t"));
            sw.run("match_cov_stmt", "T", &format!("{m}; t"));
        }
    }

    let mut out = String::new();
    out.push_str(&format!(
        "SWEEP7 total={} buckets={} parse_fails={} unique_checked={}\n",
        sw.total,
        sw.buckets.len(),
        sw.parse_fails,
        sw.cache.len()
    ));
    sw.buckets.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, count, samples) in &sw.buckets {
        out.push_str(&format!("=== BUCKET {k} count={count} ===\n"));
        for s in samples {
            out.push_str(s);
            out.push('\n');
        }
    }
    panic!("SWEEP7_RESULTS_BEGIN\n{out}\nSWEEP7_RESULTS_END");
}
