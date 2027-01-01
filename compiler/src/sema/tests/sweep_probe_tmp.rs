//! TEMPORARY exploration probe round 8 (closed unmerged after CI log capture).
//! Record construction & field projection chains, bare variant case paths,
//! operator combinations with symbolic T, and non-generic vs template parity.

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
    "record Nest { inner: Point, flag: Bool }\n",
    "record Weird { t: Int, T: Bool, Point: Int }\n",
    "variant Color { Red, Green(Int), Blue(Bool) }\n",
    "variant ParseError { InvalidDigit }\n",
    "fn u() {}\n",
    "fn truth() -> Bool { true }\n",
    "fn one() -> Int { 1 }\n",
    "fn take_int(x: Int) -> Int { x }\n",
    "fn take_bool(b: Bool) -> Bool { b }\n",
    "fn take_point(p: Point) -> Int { p.x }\n",
    "fn take_opt(o: Option<Point>) -> Int { match o { Option::Some(p) => { p.x }, Option::None => { 0 } } }\n",
    "fn id<A: Copy>(x: A) -> A { x }\n",
    "fn wrap<A: Copy>(x: A) -> Option<A> { Option::Some(x) }\n",
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A { match o { Option::Some(v) => { v }, Option::None => { d } } }\n",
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
            "fn gen<T: Copy>(t: T, o: Option<T>, n: Point, c: Color, b: Bool, k: Int){retsig}"
        );
        let plain_sig =
            format!("fn gen(t: T, o: Option<T>, n: Point, c: Color, b: Bool, k: Int){retsig}");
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
                format!("gen({ct}, {co}, Point(x: 2, y: 3), Color::Red, true, 4); print(1);")
            } else {
                format!("discard gen({ct}, {co}, Point(x: 2, y: 3), Color::Red, true, 4);")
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
fn soundness_sweep_round8_fields_records_cases_ops() {
    let mut sw = Sweep::new();

    for e in [
        "n.x",
        "n.inner",
        "p.x",
        "t.x",
        "o.x",
        "Point.x",
        "Nest(inner: n, flag: b)",
        "Nest(inner: t, flag: b)",
        "Nest(inner: n, flag: t)",
        "Nest(flag: b, inner: n)",
        "Nest(inner: Point(x: 1, y: 2), flag: true)",
        "Nest(inner: Point(y: 1, x: 2), flag: true)",
        "Nest(inner: Point(x: 1), flag: true)",
        "Nest(inner: Point(x: 1, y: 2, z: 3), flag: true)",
        "Nest(inner: Point(x: 1, y: 2), inner: n, flag: true)",
        "Point(x: n.x, y: n.y)",
        "Point(x: t, y: 2)",
        "Point(x: 1, y: t)",
        "Weird(t: 1, T: true, Point: 2)",
        "Weird(T: b, Point: n.x, t: k)",
        "Color::Red",
        "Color::Green",
        "Color::Green(1)",
        "Color::Green(t)",
        "Color::Blue(b)",
        "Color::Red(1)",
        "Color::Green()",
        "Color",
        "Nest",
        "take_point(n)",
        "take_point(t)",
        "take_opt(Option::Some(n))",
        "take_opt(o)",
        "take_int(t.x)",
        "take_bool(b)",
        "take_int(k)",
        "id(n).x",
        "id(t).x",
        "unopt(o, t).x",
        "unopt(Option::None, n).x",
        "(n).x",
        "((n)).x",
        "({ n }).x",
        "{ let q = n; q.x }",
        "-t",
        "-k",
        "!t",
        "!b",
        "t + n.x",
        "t + 1",
        "n.x + t",
        "t == n.x",
        "t == t",
        "t == id(t)",
        "t != o",
        "t < k",
        "k < t",
    ] {
        for rt in [
            "T",
            "Option<T>",
            "Point",
            "Nest",
            "Color",
            "Int",
            "Bool",
            "",
        ] {
            sw.run("field_case_expr", rt, e);
            sw.run("field_case_let", rt, &format!("let q = {e}; t"));
            sw.run("field_case_call", rt, &format!("id({e})"));
        }
    }

    // Match pattern binding names colliding with outer names (t, o, n, Point, Color, k).
    for arms in [
        "Option::Some(t) => { t }, Option::None => { 0 },",
        "Option::Some(n) => { n.x }, Option::None => { 0 },",
        "Option::Some(Point) => { 1 }, Option::None => { 0 },",
        "Option::Some(k) => { k }, Option::None => { 0 },",
        "Color::Green(n) => { n }, Color::Red => { 0 }, Color::Blue(b) => { if b { 1 } else { 2 } },",
        "Color::Green(t) => { k }, Color::Red => { 0 }, Color::Blue(t) => { k + 1 },",
    ] {
        let m = format!("match o {{ {arms} }}");
        let m2 = format!("match c {{ {arms} }}");
        let use_m = if arms.starts_with("Color") { &m2 } else { &m };
        for rt in ["T", "Int", "Bool"] {
            sw.run("pat_bind", rt, &format!("let q = {use_m}; t"));
            sw.run("pat_bind_arg", rt, &format!("id({use_m})"));
            sw.run("pat_bind_blk", rt, &format!("{{ {use_m} }}"));
        }
    }

    let mut out = String::new();
    out.push_str(&format!(
        "SWEEP8 total={} buckets={} parse_fails={} unique_checked={}\n",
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
    panic!("SWEEP8_RESULTS_BEGIN\n{out}\nSWEEP8_RESULTS_END");
}
