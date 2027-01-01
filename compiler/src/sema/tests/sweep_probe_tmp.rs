//! TEMPORARY exploration probe round 6 (closed unmerged after CI log capture).
//! User-variant match arms with payload bindings, nested block shadowing, and
//! while/loop control flow combined with symbolic T values:
//! precheck (def) vs plain-substituted Checker vs real monomorphized instances.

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
    "variant ParseError { InvalidDigit }\n",
    "fn u() {}\n",
    "fn one() -> Int { 1 }\n",
    "fn truth() -> Bool { true }\n",
    "fn take_int(x: Int) -> Int { x }\n",
    "fn take_bool(b: Bool) -> Bool { b }\n",
    "fn take_color(c: Color) -> Int { match c { Color::Red => { 0 }, Color::Green(v) => { v }, Color::Blue(_) => { 2 }, } }\n",
    "fn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    "fn id<A: Copy>(x: A) -> A { x }\n",
    "fn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\n",
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\n",
    "fn gu<A: Copy>(x: A) { let k = x; }\n",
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
            let r = self.cached(&format!("{PRE}{pf}\nfn main() {{}}\n"));
            match &r {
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
                format!("gen({ct}, {co}, c_dummy(), Point(x: 2, y: 3), true, 4); print(1);")
            } else {
                format!("discard gen({ct}, {co}, c_dummy(), Point(x: 2, y: 3), true, 4);")
            };
            let isrc = format!(
                "{PRE}{def_sig} {{ {body} }}\nfn c_dummy() -> Color {{ Color::Red }}\nfn main() {{ {call} }}\n"
            );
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

        let first_p = p_codes[0].split('=').nth(1).unwrap_or("?").to_string();
        let p_all_same = p_codes
            .iter()
            .all(|s| s.split('=').nth(1) == Some(first_p.as_str()));
        let first_r = ri_codes[0].split('=').nth(1).unwrap_or("?").to_string();
        let r_all_same = ri_codes
            .iter()
            .all(|s| s.split('=').nth(1) == Some(first_r.as_str()));

        let def_code = match &def_r {
            Ok(()) => "OK".to_string(),
            Err(s) => s.split('@').next().unwrap_or(s.as_str()).to_string(),
        };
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
        if !p_codes.iter().all(|s| s.ends_with("=OK"))
            && p_codes.iter().any(|s| s.ends_with("=OK"))
            && p_codes
                .iter()
                .any(|s| s.contains("E1101") || s.contains("E1114") || s.contains("E1115"))
        {
            // Informational only; skip printing to keep buckets focused.
        }
    }
}

#[test]
fn soundness_sweep_round6_variants_scopes_loops() {
    let mut sw = Sweep::new();

    // 1. User-variant match arms with payload bindings used alongside t / T.
    let arms_sets = [
        "Color::Red => { t }, Color::Green(v) => { v }, Color::Blue(w) => { t },",
        "Color::Red => { t }, Color::Green(v) => { t }, Color::Blue(w) => { t },",
        "Color::Red => { 1 }, Color::Green(v) => { v }, Color::Blue(w) => { 2 },",
        "Color::Red => { o }, Color::Green(v) => { Option::Some(v) }, Color::Blue(w) => { o },",
        "Color::Red => { t }, Color::Green(v) => { { let v = t; v } }, Color::Blue(w) => { { let v = 1; t } },",
        "Color::Red => { { let q = t; q } }, Color::Green(v) => { { let q = v; q } }, Color::Blue(w) => { { let q = t; q } },",
        "Color::Red => { return t; }, Color::Green(v) => { return t; }, Color::Blue(w) => { t },",
        "Color::Red => { id(t) }, Color::Green(v) => { id(t) }, Color::Blue(w) => { t },",
        "Color::Red => { unopt(o, t) }, Color::Green(v) => { unopt(o, t) }, Color::Blue(w) => { t },",
        "Color::Red => { wrap(t) }, Color::Green(v) => { wrap(t) }, Color::Blue(w) => { Option::None },",
        "Color::Red => { Point(x: 1, y: 2) }, Color::Green(v) => { Point(x: v, y: 2) }, Color::Blue(w) => { p },",
        "Color::Red => { id(Option::None) }, Color::Green(v) => { o }, Color::Blue(w) => { Option::None },",
    ];
    for a in arms_sets {
        let m = format!("match c {{ {a} }}");
        for rt in ["T", "Option<T>", "Int", "Option<Int>"] {
            sw.run("var_match_tail", rt, &m);
            sw.run("var_match_let", rt, &format!("let q = {m}; t"));
            sw.run("var_match_call", rt, &format!("id({m})"));
        }
        sw.run("var_match_discard", "", &format!("{m}; t"));
        sw.run("var_match_explicit_discard", "", &format!("discard {m}; t"));
        sw.run("var_match_stmt", "T", &format!("if b {{ {m}; }} t"));
        sw.run("var_match_stmt2", "T", &format!("match c {{ {a} }} t"));
    }

    // 2. Nested block shadowing and let scoping with T and non-T locals.
    for blk in [
        "{ let n = t; n }",
        "{ let n = 1; let n2 = n; t }",
        "{ let q = t; { let q = 1; let r = q; } t }",
        "{ let q = 1; { let q = t; } t }",
        "{ let v = t; { let v = t; v } }",
        "{ let v = 1; { let v = t; } v }",
        "{ let p = t; p }",
        "{ let p = 1; p.x }",
        "{ let c = 1; let k = c + 1; t }",
        "{ let mut x = 1; x = 2; let y = t; y }",
        "{ if b { let q = t; } else { let q = 1; } t }",
        "{ let q = if b { 1 } else { 2 }; let r = id(q); t }",
        "{ let q = id(t); let q2 = q; q2 }",
    ] {
        for rt in ["T", "Int", "Bool"] {
            sw.run("scope_blk", rt, blk);
        }
    }

    // 3. While / loop control flow with mutable locals and T values.
    let loop_bodies = [
        "let mut i = 0; while i < n { i = i + 1; } t",
        "let mut i = 0; let mut acc = t; while i < n { acc = t; if b { i = i + 1; continue; } i = i + 1; } acc",
        "let mut acc = t; while b { if n == 0 { break; } break; } acc",
        "let mut i = 0; loop { if i >= n { break; } if b { i = i + 1; continue; } i = i + 2; } t",
        "let mut i = 0; while i < n { while i < 2 { break; } i = i + 1; } t",
        "let mut x: T = t; while b { x = t; break; } x",
        "let mut x: Option<T> = o; while b { x = Option::None; break; } x",
        "while i_t(i) < n { break; } t",
        "while b { if b { continue; } break; } t",
        "loop { if b { break; } } t",
    ];
    for b in loop_bodies {
        for rt in ["T", "Option<T>", ""] {
            let stmt_rt = if rt.is_empty() {
                "t".to_string()
            } else {
                rt.to_string()
            };
            let _ = stmt_rt;
            sw.run("loop_flow", rt, b);
        }
    }

    // 4. Match on Int with literals and wildcard in symbolic and concrete contexts.
    for m in [
        "match n { 0 => { t }, 1 => { t }, _ => { t }, }",
        "match n { 0 => { 1 }, 1 => { 2 }, _ => { 3 }, }",
        "match n { 0 => { o }, _ => { wrap(t) }, }",
        "match n { 0 => { t }, _ => { return t; }, }",
    ] {
        for rt in ["T", "Option<T>", "Int"] {
            sw.run("int_match", rt, &format!("let q = {m}; t"));
            sw.run("int_match_tail", rt, m);
        }
    }

    let mut out = String::new();
    out.push_str(&format!(
        "SWEEP6 total={} buckets={} parse_fails={} unique_checked={}\n",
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
    panic!("SWEEP6_RESULTS_BEGIN\n{out}\nSWEEP6_RESULTS_END");
}
