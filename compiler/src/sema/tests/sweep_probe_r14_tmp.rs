//! Temporary soundness sweep probe round 14 (will not be merged).
//!
//! Ground-truth oracle: substitute `T` textually by concrete `Copy` types in a
//! non-generic copy of the same body and run the ordinary `Checker`. This
//! detects false-positive definition rejections (`B1`), definition misses
//! (`A1`), and error-code divergence (`A2`) without relying on monomorphization.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nvariant ParseError { Bad, Worse }\nfn gm_int<U: Copy>(u: U) -> Int { 1 }\nfn gm_bool<U: Copy>(u: U) -> Bool { true }\nfn gm_id<U: Copy>(u: U) -> U { u }\nfn gm_unit<U: Copy>(u: U) {}\nfn take_b(b: Bool) -> Bool { b }\nfn take_i(v: Int) -> Int { v }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::Bad) } }\nfn u() {}\n";

fn check_src(src: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(src, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn diag_code(src: &str, cache: &mut HashMap<String, String>) -> String {
    if let Some(s) = cache.get(src) {
        return s.clone();
    }
    let s = match check_src(src) {
        Ok(()) => "OK".to_string(),
        Err(d) => {
            let extra = if d.code.starts_with("E0") {
                "_PARSE"
            } else {
                ""
            };
            format!(
                "{}{}|{}:{}|{}",
                d.code, extra, d.location.line, d.location.column, d.message
            )
        }
    };
    cache.insert(src.to_string(), s.clone());
    s
}

fn subst_word(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur == from {
                out.push_str(to);
            } else {
                out.push_str(&cur);
            }
            cur.clear();
            out.push(ch);
        }
    }
    if cur == from {
        out.push_str(to);
    } else {
        out.push_str(&cur);
    }
    out
}

static BODIES: &[&str] = &[
    // T inside unbridged let/branch/block initializers and subsequent uses
    "let x = if n > 0 { t } else { t }; let y: Bool = x; print(y); t",
    "let x = if n > 0 { t } else { n }; let y: Bool = x; print(y); t",
    "let x = { let m = t; m }; let y: Bool = x; print(y); t",
    "let x = { let m = n; m }; let y: Int = x; print(y); t",
    "let x = match Option::Some(t) { Option::Some(v) => v, Option::None => t }; let y: Bool = x; print(y); t",
    "let x = match Option::Some(n) { Option::Some(v) => v, Option::None => t }; let y: Int = x; print(y); t",
    "let x = match Option::Some(t) { Option::Some(v) => v, Option::None => n }; print(n); t",
    "let x: Int = t; print(x); t",
    "let x: Bool = t; print(x); t",
    "let x: Option<T> = Option::Some(t); let y: Bool = x; print(y); t",
    "let x: Option<T> = Option::None; match x { Option::Some(v) => { let z: Bool = v; print(z); }, Option::None => { print(n); } } t",
    "let mut m = t; m = n; m = t; t",
    "let mut m = t; m = true; t",
    "t = n; t",
    // Blocks / loops / scope leaks / shadowing
    "{ let inner = t; let q: Int = inner; print(q); } t",
    "{ let inner = n; { let inner = t; } let q: Bool = inner; print(q); } t",
    "while n > 0 { let inner = t; break; } let after = inner; print(after); t",
    "if n > 0 { let inner = t; } else { let inner = n; } t",
    "let q = t; let q = n; q",
    "let q = t; let q = n; print(q); t",
    "{ let q = n; let q = 2; print(q); } t",
    "let x = n; let x = true; let y: Int = x; print(y); t",
    // Non-T parameter errors alongside T statements
    "let bad: Bool = 1; let y = t; t",
    "missing_name_xyz; t",
    "discard missing_name_xyz; t",
    "take_b(gm_int(t)); t",
    "take_i(gm_int(t), 2); t",
    "take_i(t, 2); t",
    // Result / propagate on non-Result T expressions and concrete Result in template
    "let v = gm_int(t)?; v",
    "let v = n?; v",
    "let v = parse_res(n > 0)?; v + n",
    "match parse_res(n > 0) { Result::Ok(v) => { let b: Bool = v; print(b); } t, Result::Err(e) => 0 }",
    // Option<T> match arm payload bindings and pattern errors mixed with T body
    "match Option::Some(t) { Option::Some(v) => { let z: Bool = v; print(z); } t, Option::None => t }",
    "match Option::Some(n) { Option::Some(v) => { let z: Bool = v; print(z); } t, Option::None => t }",
    "match Option::Some(n) { Option::Some(v) => { let z: Int = v; print(z); } t, Option::None => t }",
    "match t { Option::Some(v) => { n }, Option::None => { n } }",
    // Record construction / field access on non-T expressions with T present elsewhere
    "let p = Point(y: n, x: 1); print(p.x); t",
    "let p = Point(x: n, x: 1); print(p.x); t",
    "let p = Point(x: 1); print(p.x); t",
    "let q = gm_int(t).x; t",
    // Return position with non-T return type
    "if n > 0 { return n; } t",
    "if n > 0 { return; } t",
    "if n > 0 { return Option::Some(n); } t",
    "while n > 0 { if n > 2 { return n; } break; } t",
    // Nested calls to gm_id with T in one argument and concrete error in another
    "let x = gm_id(t); take_b(x); t",
    "let x = gm_id(t); let y: Int = gm_int(x); print(y); t",
    "if gm_bool(t) { return n; } t",
    "if t == n { return n; } t",
    "let z = t + n; t",
    "let z = !t; t",
    "print(t); t",
    "let o: Option<Int> = Option::Some(gm_int(t)); print(0); t",
];

static TYPES: &[(&str, &str)] = &[
    ("Int", "1"),
    ("Bool", "true"),
    ("Point", "Point(x: 1, y: 2)"),
    ("Option<Int>", "Option::Some(1)"),
];

#[test]
fn probe_round14_tmp() {
    let mut cache = HashMap::new();
    let mut out = Vec::new();
    let mut b1 = 0usize;
    let mut a1 = 0usize;
    let mut a2 = 0usize;
    let mut clean = 0usize;
    for body in BODIES {
        let gsrc = format!(
            "{PRE}fn probe<T: Copy>(n: Int, t: T) -> T {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        let sg = diag_code(&gsrc, &mut cache);
        let scode = sg.split('|').next().unwrap_or("").to_string();
        let mut pcodes = Vec::new();
        let mut ps = Vec::new();
        for &(ty, _) in TYPES {
            let _ = subst_word;
            let pbody = body;
            // Replace parameter type T and return type T only (never `t` variable name)
            let psig = format!(
                "{PRE}fn probe(n: Int, t: {}) -> {} {{\n    {pbody}\n}}\nfn main() {{}}\n",
                ty, ty
            );
            let p_res = diag_code(&psig, &mut cache);
            let pc = p_res.split('|').next().unwrap_or("").to_string();
            p_codes_real(&mut pcodes, &pc);
            ps.push(format!("T={}: {}", ty, p_res));
        }
        let all_ok = pcodes.iter().all(|c| c == "OK");
        let none_ok = pcodes.iter().all(|c| c != "OK");
        let all_same = pcodes.windows(2).all(|w| w[0] == w[1]);
        if all_ok && sg != "OK" && scode != "E1137" && scode != "E1138" && scode != "E1139" {
            b1 += 1;
            out.push(format!(
                "B1_FALSE_REJECTION s={sg} body={body}\n    {}",
                ps.join("\n    ")
            ));
        } else if sg == "OK" && none_ok && !pcodes.iter().any(|c| c.starts_with("E1137")) {
            a1 += 1;
            out.push(format!(
                "A1_DEF_MISS s=OK body={body}\n    {}",
                ps.join("\n    ")
            ));
        } else if sg != "OK"
            && all_same
            && pcodes[0] != "OK"
            && scode != pcodes[0]
            && scode != "E1137"
            && scode != "E1138"
        {
            a2 += 1;
            out.push(format!(
                "A2_DEF_CODE_DIVERGES s={sg} body={body}\n    {}",
                ps.join("\n    ")
            ));
        } else {
            clean += 1;
        }
    }
    let summary = format!(
        "R14_SUMMARY bodies={} clean={} b1={} a1={} a2={} checked={}",
        BODIES.len(),
        clean,
        b1,
        a1,
        a2,
        cache.len()
    );
    out.insert(0, summary);
    panic!(
        "SWEEP14_RESULTS_BEGIN\n{}\nSWEEP14_RESULTS_END",
        out.join("\n")
    );
}

fn p_codes_real(v: &mut Vec<String>, c: &str) {
    v.push(c.to_string());
}
