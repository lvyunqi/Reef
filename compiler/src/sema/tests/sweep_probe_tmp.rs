//! TEMPORARY exploration probe round 2e (closed unmerged after CI log capture).
//! Three-way differential: template definition precheck (def) vs expanded
//! instance check (inst) vs plain-substituted ordinary check (plain_sub).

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
    String::from_utf8(out).expect("ascii/utf8 substitution preserves utf8")
}

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "record Flags { on: Bool, n: Int }\n",
    "variant Color { Red, Green(Int) }\n",
    "variant ParseError { InvalidDigit }\n",
    "fn u() {}\n",
    "fn truth() -> Bool { true }\n",
    "fn one() -> Int { 1 }\n",
    "fn take_int(x: Int) -> Int { x }\n",
    "fn take_bool(b: Bool) -> Bool { b }\n",
    "fn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn u_res() -> Result<Int, ParseError> { parse_res(true) }\n",
    "fn u_bool(b: Bool) -> Bool { b }\n",
    "fn id<A: Copy>(x: A) -> A { x }\n",
    "fn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\n",
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\n",
    "fn gi<A: Copy>(x: A) -> Int { let k = x; 1 }\n",
    "fn gb<A: Copy>(x: A) -> Bool { let k = x; true }\n",
    "fn gu<A: Copy>(x: A) { let k = x; }\n",
);

const SIG_TAIL: &str = "gen<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int, p: Point)";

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
    parse_fails: usize,
    total: usize,
}

impl Sweep {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            cache: HashMap::new(),
            parse_fails: 0,
            total: 0,
        }
    }

    fn plain_cached(&mut self, key: &str, src: &str) -> Result<(), String> {
        if let Some(r) = self.cache.get(key) {
            return r.clone();
        }
        let r = check_m2(src)
            .map_err(|d| format!("{}@{}:{}", d.code, d.location.line, d.location.column));
        self.cache.insert(key.to_string(), r.clone());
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
        let def_sig = format!("fn {SIG_TAIL}{retsig}");
        let plain_header = format!("fn gen(t: T, o: Option<T>, b: Bool, n: Int, p: Point){retsig}");
        let inst_src = format!("{PRE}{def_sig} {{ {body} }}\nfn main() {{}}\n");
        let def_r = check_m2(&inst_src);
        if matches!(&def_r, Err(d) if d.code.starts_with("E02")) {
            self.parse_fails += 1;
            self.push(
                &format!("PARSE_FAIL_DEF tag={tag}"),
                format!("body={body} err={:?}", def_r.err().map(|d| d.code)),
            );
            return;
        }

        let mut p_ok = 0usize;
        let mut p_codes: Vec<String> = Vec::new();
        let mut p_all_same = true;
        let mut p_first: Option<String> = None;
        for (label, rep) in SUBS {
            let pf = format!(
                "{}\nfn main() {{}}\n",
                subst_t_word(&format!("{plain_header} {{ {body} }}"), rep)
            );
            let key = format!("{PRE}{pf}");
            let r = self.plain_cached(&key, &key);
            match &r {
                Ok(()) => {
                    p_ok += 1;
                    p_codes.push(format!("{label}=OK"));
                    p_all_same = false;
                }
                Err(s) => {
                    let c = s.split('@').next().unwrap_or(s).to_string();
                    p_codes.push(format!("{label}={c}"));
                    if let Some(f) = &p_first {
                        if f != &c {
                            p_all_same = false;
                        }
                    } else {
                        p_first = Some(c);
                    }
                }
            }
        }

        let mut real_inst_codes: Vec<String> = Vec::new();
        let mut ri_ok = 0usize;
        for (label, call_t, call_o) in REAL_CALLS {
            let call = if rt.is_empty() {
                format!("gen({call_t}, {call_o}, true, 1, Point(x: 1, y: 2)); print(1);")
            } else {
                format!("discard gen({call_t}, {call_o}, true, 1, Point(x: 1, y: 2));")
            };
            let main_body = if body.contains("parse_res(b)") || body.contains("Result") {
                // keep main return non-Result; only inner template returns Result
                call.clone()
            } else {
                call.clone()
            };
            let isrc = format!("{PRE}{def_sig} {{ {body} }}\nfn main() {{ {main_body} }}\n");
            let _ = label;
            let rr = self.plain_cached(&isrc, &isrc);
            match &rr {
                Ok(()) => {
                    ri_ok += 1;
                    real_inst_codes.push(format!("{label}=OK"));
                }
                Err(s) => {
                    let c = s.split('@').next().unwrap_or(s).to_string();
                    real_inst_codes.push(format!("{label}={c}"));
                }
            }
        }
        let ri_all_same = real_inst_codes
            .iter()
            .all(|s| s.split('=').nth(1) == real_inst_codes[0].split('=').nth(1));
        let inst_res = if ri_ok == 5 {
            "ALL_OK".to_string()
        } else if ri_all_same {
            let c0 = real_inst_codes[0]
                .split('=')
                .nth(1)
                .unwrap_or("?")
                .to_string();
            format!("ALL_FAIL({c0})")
        } else {
            format!("MIXED({})", real_inst_codes.join(","))
        };

        // Bucket 1 (new high-signal): def rejects, yet EVERY real monomorphized instance is accepted by the ordinary Checker.
        if def_r.is_err() && ri_ok == 5 {
            let d = def_r.as_ref().err().unwrap();
            self.push(
                &format!(
                    "R5_DEF_REJECT_BUT_REAL_INST_ALL_OK tag={tag} def={}",
                    d.code
                ),
                format!(
                    "rt={rt} body={body}\n  def_msg={} help={}",
                    d.message, d.help
                ),
            );
        }
        // Bucket 2 (new high-signal): def accepts, yet EVERY real monomorphized instance fails with the same non-E1137 code (precheck miss!).
        if def_r.is_ok() && ri_ok == 0 && ri_all_same {
            let c0 = real_inst_codes[0].split('=').nth(1).unwrap_or("?");
            if c0 != "E1137" && c0 != "E1138" && c0 != "E1139" {
                self.push(
                    &format!("R5_PRECHECK_MISS_REAL_INST_ALL_FAIL({c0}) tag={tag}"),
                    format!("rt={rt} body={body}"),
                );
            }
        }

        let def_ok = def_r.is_ok();
        let p_code_label = if p_ok == 5 {
            "P_ALL_OK".to_string()
        } else if p_all_same {
            format!("P_ALL_FAIL({})", p_first.clone().unwrap_or_default())
        } else {
            format!("P_MIXED({})", p_codes.join(","))
        };

        let skip_noise = matches!(p_first.as_deref(), Some("E1137" | "E1138" | "E1139"));
        if def_ok && p_all_same && p_ok == 0 && !skip_noise {
            let d = def_r.err();
            let _ = d;
            let bkey = format!("A_PRECHECK_MISS tag={tag} inst={inst_res} {p_code_label}");
            let sample = format!("rt={rt} body={body}");
            self.push(&bkey, sample);
        } else if !def_ok && p_all_same && p_ok == 0 {
            if let Err(d) = &def_r
                && d.code != p_first.clone().unwrap_or_default()
            {
                let bkey = format!(
                    "C_BOTH_FAIL_DIFF_CODE tag={tag} def={} plain={} inst={}",
                    d.code,
                    p_first.clone().unwrap_or_default(),
                    inst_res
                );
                let sample = format!(
                    "rt={rt} body={body}\n  def_msg={} help={}",
                    d.message, d.help
                );
                self.push(&bkey, sample);
            }
        } else if !def_ok {
            let def_code = def_r.as_ref().err().map(|d| d.code).unwrap_or("OK");
            let bkey = format!("B_DEF_REJECT tag={tag} def={def_code} {p_code_label}");
            let sample = if p_ok == 5 {
                format!(
                    "rt={rt} body={body}\n  def={def_code} {} help={}",
                    def_r
                        .as_ref()
                        .err()
                        .map(|d| d.message.as_str())
                        .unwrap_or(""),
                    def_r.as_ref().err().map(|d| d.help.as_str()).unwrap_or("")
                )
            } else {
                format!("rt={rt} body={body} def={def_code} p={p_codes:?}")
            };
            self.push(&bkey, sample);
        }
        let _ = inst_res;
    }
}

#[test]
fn soundness_sweep_round2_three_way() {
    let mut sw = Sweep::new();
    let plain_vals = [
        "1",
        "true",
        "n",
        "b",
        "p.x",
        "take_int(n)",
        "print(1)",
        "u()",
    ];
    let result_vals = [
        "parse_res(b)",
        "Result::Ok(1)",
        "Result::Err(ParseError::InvalidDigit)",
        "parse_res(true)?",
        "u_res()",
        "parse_bool(b)",
    ];
    let t_vals = ["t", "id(t)", "wrap(t)", "unopt(o, t)"];
    let branch_tails = [
        "t",
        "v",
        "1",
        "n",
        "o",
        "Option::None",
        "parse_res(b)",
        "print(1)",
        "u()",
        "Result::Ok(1)",
    ];

    for tail in branch_tails {
        let forms = [
            format!("if b {{ {tail} }} else {{ t }}"),
            format!("if b {{ t }} else {{ {tail} }}"),
            format!("match o {{ Option::Some(v) => {{ t }}, Option::None => {{ {tail} }} }}"),
            format!("match o {{ Option::Some(v) => {{ {tail} }}, Option::None => {{ t }} }}"),
            format!("{{ let z = 1; {tail} }}"),
        ];
        for f in forms {
            for rt in ["T", "Option<T>", "Int", "Bool", ""] {
                sw.run("branch_pos", rt, &f);
                sw.run("return_branch", rt, &format!("return {f}; t"));
            }
        }
    }

    for pv in plain_vals.iter().chain(result_vals.iter()).copied() {
        sw.run("ret_plain", "T", &format!("return {pv};"));
        sw.run("ret_plain", "Option<T>", &format!("return {pv};"));
        sw.run("tail_plain", "T", pv);
        sw.run("tail_plain", "Option<T>", pv);
        sw.run("ret_plain", "Int", &format!("return {pv};"));
        sw.run("let_T", "Int", &format!("let x: T = {pv}; n"));
        sw.run("let_T", "T", &format!("let x: T = {pv}; t"));
        sw.run("let_optT", "T", &format!("let x: Option<T> = {pv}; t"));
        sw.run("let_noann", "T", &format!("let x = {pv}; t"));
        sw.run("call_arg_U", "T", &format!("let q = id({pv}); t"));
        sw.run("call_arg_U_stmt", "T", &format!("id({pv}); t"));
        sw.run("call_arg_optU", "T", &format!("let q = wrap({pv}); t"));
        sw.run("call_arg2", "T", &format!("let q = unopt(o, {pv}); t"));
        sw.run("print_arg", "T", &format!("print({pv}); t"));
        sw.run("discard", "T", &format!("discard {pv}; t"));
        sw.run("cond_if", "T", &format!("if {pv} {{ t }} else {{ t }}"));
        sw.run("while_cond", "T", &format!("while {pv} {{ break; }} t"));
        sw.run(
            "construct_field",
            "T",
            &format!("let q = Point(x: {pv}, y: 2); t"),
        );
        sw.run(
            "construct_field",
            "Int",
            &format!("let q = Point(x: {pv}, y: 2); q.x"),
        );
        sw.run(
            "bool_construct_field",
            "T",
            &format!("let q = Flags(on: {pv}, n: 1); t"),
        );
        sw.run(
            "match_scrutinee",
            "T",
            &format!("match {pv} {{ Option::Some(v) => {{ t }}, Option::None => {{ t }} }}"),
        );
        sw.run(
            "match_opt_int_scrutinee",
            "T",
            &format!("match {pv} {{ 1 => {{ t }}, _ => {{ t }} }}"),
        );
        sw.run(
            "case_payload",
            "T",
            &format!("let q = Option::Some({pv}); t"),
        );
        sw.run("paren_ret", "T", &format!("return ({pv});"));
        sw.run("unary_operand", "T", &format!("let x = -{pv}; t"));
        sw.run("binary_operand", "T", &format!("let x = 1 + {pv}; t"));
        sw.run("eq_operand", "T", &format!("let x = b == {pv}; t"));
    }

    for tv in t_vals {
        sw.run("ret_Tval_Intrt", "Int", &format!("return {tv};"));
        sw.run("tail_Tval_Intrt", "Int", tv);
        sw.run("let_concrete_from_T", "T", &format!("let x: Int = {tv}; t"));
        sw.run("let_bool_from_T", "T", &format!("let x: Bool = {tv}; t"));
        sw.run(
            "arg_plain_from_T",
            "T",
            &format!("let x = take_int({tv}); t"),
        );
        sw.run(
            "arg_bool_from_T",
            "T",
            &format!("let x = take_bool({tv}); t"),
        );
        sw.run(
            "arg_opt_plain_from_T",
            "T",
            &format!("let x = id({tv}); let y: Option<Int> = {tv}; t"),
        );
        sw.run("cond_T", "T", &format!("if {tv} {{ t }} else {{ t }}"));
        sw.run("bin_T", "T", &format!("let x = {tv} + 1; t"));
        sw.run("print_T", "T", &format!("print({tv}); t"));
        sw.run("q_T", "T", &format!("let x = {tv}?; t"));
        sw.run(
            "match_T_scrutinee",
            "T",
            &format!("match {tv} {{ 1 => {{ t }}, _ => {{ t }} }}"),
        );
        sw.run("field_T", "T", &format!("let x = {tv}.x; t"));
        sw.run(
            "nested_opt_payload",
            "Option<T>",
            &format!("Option::Some({tv})"),
        );
        sw.run("opt_none_in_T", "T", "Option::None");
        sw.run("opt_none_in_optT", "Option<T>", "Option::None");
        sw.run("let_opt_none_T", "T", "let x: T = Option::None; t");
        sw.run(
            "let_opt_none_optT",
            "Option<T>",
            "let x: Option<T> = Option::None; t",
        );
    }

    for e in result_vals.iter().chain(plain_vals.iter()).copied() {
        sw.run("res_ret_tail_T", "T", e);
        sw.run("res_ret_tail_resInt", "Result<Int, ParseError>", e);
        sw.run(
            "res_let_resInt",
            "T",
            &format!("let x: Result<Int, ParseError> = {e}; t"),
        );
        sw.run(
            "res_ret_stmt_resInt",
            "Result<Int, ParseError>",
            &format!("return {e}; n"),
        );
    }

    for b in [
        "if b { return t; } else { t }",
        "if b { t } else { t }",
        "{ let k = 1; t }",
        "match o { Option::Some(v) => { v }, Option::None => { t } }",
        "if b { 1 } else { 2 }",
    ] {
        for rt in ["T", "Option<T>", "Int", ""] {
            sw.run("diverging_or_block_pos", rt, b);
            sw.run("diverging_or_block_arg", rt, &format!("let q = id({b}); t"));
        }
    }

    // Precedence: inner non-T error vs Copy-bound E1137 on the outer T node.
    let prec_exprs = [
        "t + missing",
        "t == missing",
        "print(missing)",
        "-t + missing",
        "take_int(t) + missing",
        "take_int(missing) + t",
        "missing_fn(t)",
        "t.x + missing",
    ];
    for expr in prec_exprs {
        sw.run(
            "precedence_E1137_vs_inner",
            "T",
            &format!("let x = {expr}; t"),
        );
        sw.run(
            "precedence_ret_E1137_vs_inner",
            "Int",
            &format!("return {expr};"),
        );
    }

    let mut parse_only = 0usize;
    for (k, _, _) in &sw.buckets {
        if k.starts_with("PARSE_FAIL_DEF") {
            parse_only += 1;
        }
    }

    // Round 3 additions: deep Option<T> / T positions with non-T blocks, Result leaves,
    // nested templates in symbolic parameter positions, patterns and match joins.
    let opt_wrappers = [
        ("rt_optT", "Option<T>"),
        ("rt_optOptT", "Option<Option<T>>"),
        ("rt_T", "T"),
        ("rt_ResInt", "Result<Int, ParseError>"),
        ("rt_Bool", "Bool"),
    ];
    let non_t_tails = [
        "Option::None",
        "{ let z = 1; Option::None }",
        "if b { Option::None } else { Option::None }",
        "match o { Option::Some(v) => { Option::None }, Option::None => { Option::None } }",
        "match b { true => { Option::None }, false => { Option::None } }",
        "{ let z = Option::None; Option::None }",
        "if b { o } else { Option::None }",
        "if b { Option::Some(t) } else { Option::None }",
        "if b { 1 } else { Option::None }",
        "parse_res(b)",
        "{ let z = 1; parse_res(b) }",
        "if b { parse_res(b) } else { parse_res(b) }",
        "Result::Ok(1)",
        "Result::Ok(t)",
        "Result::Ok(o)",
        "Result::Err(ParseError::InvalidDigit)",
        "parse_res(b)?",
        "parse_bool(b)?",
        "id(parse_res(b))",
        "id(id(t))",
        "wrap(t)",
        "wrap(o)",
        "unopt(o, t)",
        "unopt(o, t)",
        "unopt(Option::None, t)",
        "unopt(o, Option::None)",
        "id(Option::None)",
        "id(Result::Ok(1))",
        "id(u())",
        "print(u())",
        "missing_fn(t)",
        "u().x",
        "Point(x: t, y: 1)",
        "Point(x: 1, y: t)",
        "Point(x: p.x, y: n)",
        "Point(y: 1, x: 2)",
        "Point(x: 1)",
        "Point(1, 2)",
        "Color::Green(n)",
        "Color::Green(t)",
        "Color::Missing",
        "Option::Some(u())",
        "Option::Some(parse_res(b))",
        "Option::Some(Option::Some(t))",
        "if b { t } else { u() }",
        "if b { t } else { parse_res(b) }",
        "if b { t } else { Result::Ok(1) }",
        "if b { return t; } else { t }",
        "{ if b { return t; } else { return t; } }",
        "if b { loop {} } else { t }",
        "{ return t; }",
    ];
    for (tag, rt) in opt_wrappers {
        for e in &non_t_tails {
            let e: &str = e;
            sw.run(tag, rt, e);
            sw.run(&format!("{tag}_ret"), rt, &format!("return {e};"));
            sw.run(
                &format!("{tag}_letann"),
                "Int",
                &format!("let v: {rt} = {e}; t"),
            );
        }
    }

    // Nested if/match combinations with mixed symbolic and concrete arms (call-arg positions).
    let inner = [
        "t",
        "o",
        "1",
        "Option::None",
        "Option::Some(t)",
        "parse_res(b)",
        "u()",
    ];
    for a in inner {
        for b in inner {
            for cond in ["b", "t", "u()"] {
                let f = format!("if {cond} {{ {a} }} else {{ {b} }}");
                for rt in ["T", "Option<T>", "Int", "Bool", ""] {
                    sw.run("deep_if_pos", rt, &f);
                    sw.run(
                        "deep_if_letann_opt",
                        "T",
                        &format!("let v: Option<T> = {f}; t"),
                    );
                    sw.run("deep_if_letann_t", "Int", &format!("let v: T = {f}; n"));
                    sw.run("deep_if_call_U", "T", &format!("let v = id({f}); t"));
                }
            }
        }
    }

    // Round 4 additions: match arm left-to-right context, nested Option shapes,
    // statement positions, mutation/shadowing and discard rules.
    let m_scrut = ["o", "Option::Some(n)", "b", "n", "wrap(t)"];
    let m_arms = [
        (
            "match o { Option::Some(v) => { __A__ }, Option::None => { __B__ } }",
            true,
        ),
        (
            "match Option::Some(n) { Option::Some(v) => { __A__ }, Option::None => { __B__ } }",
            true,
        ),
        ("match b { true => { __A__ }, false => { __B__ } }", true),
        ("match n { 1 => { __A__ }, _ => { __B__ } }", true),
    ];
    let ab_vals = [
        "t",
        "v",
        "o",
        "Option::None",
        "Option::Some(t)",
        "1",
        "true",
        "{ let z = 1; Option::None }",
        "if b { Option::None } else { t }",
    ];
    for (tpl, _) in m_arms {
        for a in ab_vals {
            for bv in ab_vals {
                if a.contains("t") && tpl.contains("__A__") && !tpl.contains("Option::") {
                    // `match b`/`match n` with bare `t` arms is E1137 on the pattern/join depending on order;
                    // still valid to run because `plain_sub` checks the substituted concrete program.
                }
                let e = tpl.replace("__A__", a).replace("__B__", bv);
                let e_use = e;
                for rt in ["T", "Option<T>", "Int", "Bool", ""] {
                    sw.run("m4_pos", rt, &e_use);
                    sw.run("m4_callU", "T", &format!("let q = id({e_use}); t"));
                    sw.run("m4_callOptU", "T", &format!("let q = wrap({e_use}); t"));
                }
            }
        }
    }
    let _ = m_scrut;

    // Nested Option<Option<T>> / Option<T> argument shape mismatches and cross-pair agreements.
    let opt_args = [
        "t",
        "o",
        "Option::None",
        "Option::Some(t)",
        "Option::Some(o)",
        "Option::Some(Option::None)",
    ];
    for f1 in opt_args {
        for f2 in opt_args {
            for rt in ["T", "Option<T>", "Option<Option<T>>"] {
                sw.run(
                    "nested_opt_shape",
                    rt,
                    &format!("let a: {rt} = {f1}; let b2: {rt} = {f2}; t"),
                );
                sw.run(
                    "unopt_nested_call",
                    "Option<Option<T>>",
                    &format!("unopt({f1}, {f2})"),
                );
                sw.run("id_nested_opt", rt, &format!("id({f1})"));
            }
        }
    }

    // Statement positions and binding/mutation rules inside templates.
    for sb in [
        "t = t;",
        "n = t;",
        "n = 5;",
        "let t = 1;",
        "let n = 2; let n = 3;",
        "{ let t = 1; }",
        "{ let n = 1; }",
        "discard t;",
        "discard o;",
        "discard 1;",
        "discard u();",
        "u();",
        "gu(t);",
        "id(t);",
        "discard 1 + 1;",
        "print(t);",
        "print(n);",
        "if b { t }",
        "if b { n } else { 2 }",
        "while b { discard t; }",
        "while b { break; }",
        "break;",
        "continue;",
        "return;",
        "return t;",
    ] {
        // Replace `1 + 1;` and `t;` with statement-valid forms (`discard` for non-calls).
        let fixed = sb
            .replace("t; }", "discard t; }")
            .replace("1 + 1;", "discard 1 + 1;");
        let fixed = if sb == "t = t;"
            || sb.starts_with("let ")
            || sb.starts_with("{ let")
            || sb.starts_with("if ")
            || sb.starts_with("while ")
            || sb == "break;"
            || sb == "continue;"
            || sb == "return;"
            || sb == "return t;"
        {
            sb.to_string()
        } else {
            fixed
        };
        for rt in ["T", "Option<T>", "Int", ""] {
            let tail = match rt {
                "T" => "t",
                "Option<T>" => "o",
                "Int" => "n",
                _ => "print(1);",
            };
            sw.run("stmt_rule", rt, &format!("{fixed} {tail}"));
        }
    }
    sw.buckets.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = format!(
        "SWEEP total={} buckets={} parse_fail_buckets={} parse_fails={} unique_plain_checked={}\n",
        sw.total,
        sw.buckets.len(),
        parse_only,
        sw.parse_fails,
        sw.cache.len()
    );
    for (k, cnt, items) in &sw.buckets {
        out.push_str(&format!("=== BUCKET {k} count={cnt} ===\n"));
        for it in items {
            out.push_str(it);
            out.push('\n');
        }
    }
    panic!("SWEEP3_RESULTS_BEGIN\n{out}\nSWEEP3_RESULTS_END");
    // Round 5 new dimensions: nested template call chains, explicit discard, mutability, loop/branch forwarding, field/record shapes.
    let deep_exprs = [
        "id(id(t))",
        "id(wrap(t))",
        "wrap(id(t))",
        "id(unopt(o, t))",
        "unopt(wrap(t), t)",
        "unopt(o, unopt(o, t))",
        "unopt(Option::None, unopt(o, t))",
        "unopt(wrap(o), o)",
        "id(unopt(Option::Some(t), t))",
        "id(unopt(Option::None, t))",
        "id(Option::Some(unopt(o, t)))",
        "id(if b { o } else { wrap(t) })",
        "id(match o { Option::Some(v) => { v }, Option::None => { t } })",
        "id(match wrap(t) { Option::Some(v) => { v }, Option::None => { t } })",
        "unopt(if b { o } else { Option::None }, t)",
        "id(if b { Option::None } else { o })",
        "id(match o { Option::Some(v) => { o }, Option::None => { Option::None } })",
        "unopt(Option::Some(Option::Some(t)), Option::Some(o))",
        "unopt(Option::Some(o), Option::Some(t))",
    ];
    for e in deep_exprs {
        for rt in ["T", "Option<T>", "Option<Option<T>>", "Int"] {
            sw.run("r5_deep_call", rt, &format!("let v = {e}; v"));
            sw.run("r5_deep_tail", rt, e);
        }
    }

    for st in [
        "discard t; t",
        "discard o; t",
        "discard id(t); t",
        "discard wrap(t); t",
        "discard u(); t",
        "discard gu(t); t",
        "discard print(1); t",
        "(id(t)); t",
        "(wrap(t)); t",
        "id(t); t",
        "wrap(t); t",
        "let mut m: T = t; m = t; m",
        "let mut m = t; m = t; m",
        "let mut m = 1; m = t; t",
        "let mut m: Option<T> = o; m = Option::None; m",
        "let mut m: Option<T> = Option::None; m = o; m",
        "let mut m: Option<T> = o; if b { m = Option::None; } m",
        "while b { break; } t",
        "loop { if b { break; } break; } t",
        "loop { let q = t; if b { return t; } break; } t",
        "if b { return t; } else { return t; }",
        "if b { return t; } t",
        "match b { true => { return t; }, false => { return t; }, }",
        "let q: T = loop { break t; }; q",
        "let q: T = if b { loop { break t; } } else { t }; q",
    ] {
        for rt in ["T", "Option<T>", ""] {
            sw.run("r5_stmt", rt, st);
        }
    }

    for rt in ["Point", "Color"] {
        for b in [
            "Point(x: n, y: 1)",
            "Point(x: p.x, y: 2)",
            "Color::Green(n)",
            "Color::Red",
            "if b { Color::Red } else { Color::Green(n) }",
        ] {
            sw.run("r5_concrete_ret", rt, &format!("{b}"));
        }
    }
}
