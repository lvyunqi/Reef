//! Soundness sweep over control-flow-carrying `T: Copy` templates (loops,
//! multi-site `return`, nested mutable assignments, inner `let` shadowing of
//! local `T` bindings, and calls into helper templates with mixed `Point`,
//! `Int` and `Bool` parameters).
//!
//! Every case is valid for all ten `Copy` substitutions in `substs()`.
//! The test checks three invariants: plain `T = concrete` counterparts pass
//! `check_with_edition`, uncalled templates pass definition-site precheck,
//! and instantiating each template for all ten substitutions passes full
//! checking (no `E1137` or type mismatch escapes after monomorphization).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRELUDE: &str = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
fn p_mk(x: Int, y: Int) -> Point { Point(x: x, y: y) }
fn gt<B: Copy>(v: B, flag: Bool) -> Bool { let keep = v; flag }
fn pi<A: Copy>(v: A, n: Int) -> Int { let keep = v; n + 1 }
fn swap_opt<Q: Copy>(o: Option<Q>, fb: Q) -> Option<Q> {
    match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::Some(fb) } }
}
fn box2<M: Copy>(x: M) -> Option<Option<M>> { Option::Some(Option::Some(x)) }
fn unbox2<N: Copy>(oo: Option<Option<N>>, fb: N) -> N {
    match oo {
        Option::Some(inner) => { match inner { Option::Some(v) => { v }, Option::None => { fb } } },
        Option::None => { fb }
    }
}
fn pick3<K: Copy>(a: K, b: K, c: K, i: Int) -> K {
    if i == 0 { a } else {
        if i == 1 { b } else { c }
    }
}
fn id2<J: Copy>(x: J) -> J { x }
fn wrap1<I: Copy>(x: I) -> Option<I> { Option::Some(x) }
fn unopt<U: Copy>(o: Option<U>, d: U) -> U { match o { Option::Some(v) => { v }, Option::None => { d } } }
fn swap_val<S: Copy>(a: S, b: S, first: Bool) -> S { if first { a } else { b } }
fn swap_p<T: Copy>(t: T, p: Point, f: Bool) -> T { let k = p; if f { t } else { t } }
fn opt_p<T: Copy>(t: T, p: Point, f: Bool) -> Option<T> { let k = p; if f { Option::Some(t) } else { Option::None } }
"#;

fn substs() -> [(&'static str, &'static str, &'static str); 10] {
    [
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
        (
            "Option<Bool>",
            "Option::Some(true)",
            "Option::Some(Option::Some(false))",
        ),
        (
            "Option<Point>",
            "Option::Some(Point(x: 1, y: 2))",
            "Option::Some(Option::Some(Point(x: 2, y: 3)))",
        ),
        (
            "Option<Option<Int>>",
            "Option::Some(Option::Some(5))",
            "Option::Some(Option::Some(Option::Some(6)))",
        ),
        (
            "Option<Color>",
            "Option::Some(Color::Red)",
            "Option::Some(Option::Some(Color::Green(1)))",
        ),
        (
            "Option<Option<Bool>>",
            "Option::Some(Option::Some(true))",
            "Option::Some(Option::Some(Option::Some(false)))",
        ),
    ]
}

fn subst_annotations(text: &str, concrete: &str) -> String {
    text.replace(
        ": Option<Option<T>>",
        &format!(": Option<Option<{concrete}>>"),
    )
    .replace(": Option<T>", &format!(": Option<{concrete}>"))
    .replace(": T", &format!(": {concrete}"))
}

fn cases_part_0() -> Vec<(&'static str, &'static str)> {
    vec![
        ("T", r#"if b { return t; } t"#),
        ("T", r#"if b { return id2(t); } t"#),
        ("T", r#"if b { { return t; } } t"#),
        (
            "T",
            r#"let mut r: T = t; if b { r = pick3(t, t, t, n); return r; } r"#,
        ),
        ("Option<T>", r#"if b { return wrap1(t); } o"#),
        ("Option<T>", r#"if b { return o; } wrap1(t)"#),
        (
            "Option<T>",
            r#"match o { Option::Some(v) => { return wrap1(v); }, Option::None => {} } wrap1(t)"#,
        ),
        (
            "Option<Option<T>>",
            r#"if b { return box2(t); } box2(unbox2(box2(t), t))"#,
        ),
        (
            "T",
            r#"if n > 0 { if b { return t; } else { return unbox2(box2(t), t); } } t"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; let mut i = 0; while i < n { acc = id2(acc); i = i + 1; } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; let mut i = 0; while i < n { if i == 2 { i = i + 1; continue; } acc = unopt(swap_opt(o, acc), t); i = i + 1; } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; let mut i = 0; while i < n { i = i + 1; if i == 3 { break; } acc = pick3(acc, t, t, i); } acc"#,
        ),
        (
            "Option<T>",
            r#"let mut acc: Option<T> = o; let mut i = 0; while i < n { i = i + 1; acc = swap_opt(acc, t); if gt(acc, b) { break; } } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; loop { acc = unbox2(box2(acc), t); break; } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; loop { if b { acc = unopt(o, t); } break; } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; loop { { let mut inner: T = acc; inner = id2(t); acc = inner; } break; } acc"#,
        ),
        (
            "Option<T>",
            r#"let mut cur: Option<T> = wrap1(t); let mut i = 0; while i < n { i = i + 1; cur = if b { Option::Some(t) } else { cur }; } cur"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; { acc = unbox2(box2(t), t); } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; if b { acc = pick3(t, t, t, n); } else { acc = unopt(o, t); } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; match o { Option::Some(v) => { acc = v; }, Option::None => { acc = t; } } acc"#,
        ),
        (
            "Option<T>",
            r#"let mut acc: Option<T> = o; { let inner_v: T = t; acc = wrap1(inner_v); } acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; let delta = { let local_t: T = id2(t); acc = local_t; pi(local_t, n) }; acc"#,
        ),
        (
            "T",
            r#"let mut acc: T = t; match o { Option::Some(v) => { acc = swap_val(v, t, b); }, Option::None => {} } acc"#,
        ),
        ("T", r#"swap_p(t, p_mk(1, 2), b)"#),
    ]
}

fn cases_part_1() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "T",
            r#"if gt(t, b) { t } else { swap_p(t, p_mk(n, 1), !b) }"#,
        ),
        ("Option<T>", r#"opt_p(t, p_mk(n, n), b)"#),
        ("T", r#"let z = pi(o, n); swap_p(t, p_mk(z, n), z > 0)"#),
        ("T", r#"pick3(id2(t), unbox2(box2(t), t), unopt(o, t), n)"#),
        (
            "T",
            r#"let mut a: T = id2(t); a = unopt(swap_opt(o, a), t); a"#,
        ),
        ("T", r#"unbox2(box2(pick3(t, t, t, n)), t)"#),
        ("Option<T>", r#"swap_opt(o, unbox2(box2(t), t))"#),
        (
            "T",
            r#"{ let k = p_mk(n, 3).x; swap_p(t, p_mk(k, pi(t, 1)), gt(t, b)) }"#,
        ),
        (
            "Option<T>",
            r#"if p_mk(n, 1).x > 0 { wrap1(t) } else { swap_opt(o, t) }"#,
        ),
        ("T", r#"unopt(o, if gt(t, b) { t } else { id2(t) })"#),
        ("T", r#"{ let q = Option::Some(id2(t)); unopt(q, t) }"#),
        ("T", r#"let x = t; { let x = 5; let y = pi(x, n); } x"#),
        (
            "T",
            r#"let x: T = t; let x2 = x; { let x = Point(x: 1, y: 2); let _k = x.x; } x2"#,
        ),
        (
            "T",
            r#"let mut v: T = t; { let v = 1; let z = v + 1; } v = t; v"#,
        ),
        (
            "T",
            r#"{ let a = t; { let a = unbox2(box2(a), a); id2(a) } }"#,
        ),
        ("T", r#"(((id2(unopt((o), (t))))))"#),
        ("T", r#"{ (({ let inner_x: T = t; inner_x })) }"#),
        ("T", r#"if (b) { ({ let w = t; w }) } else { (t) }"#),
        (
            "Option<T>",
            r#"if (b) { (Option::Some((t))) } else { (o) }"#,
        ),
        (
            "T",
            r#"let m = pi(t, n) * 2; if m > n { t } else { id2(t) }"#,
        ),
        (
            "T",
            r#"let c = gt(t, b) || (pi(t, n) > 0 && b); if c { t } else { unopt(o, t) }"#,
        ),
        ("Bool", r#"gt(t, gt(o, true) && (pi(t, n) > 1))"#),
        ("Int", r#"pi(t, n) + pi(unopt(o, t), n) * 2"#),
        ("Bool", r#"if gt(t, b) { pi(t, n) == 1 } else { false }"#),
    ]
}

fn cases() -> Vec<(&'static str, &'static str)> {
    let mut v = cases_part_0();
    v.extend(cases_part_1());
    v
}

fn template_source(ret_ty: &str, body: &str) -> String {
    format!(
        "{PRELUDE}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int) -> {ret_ty} {{ {body} }}\n"
    )
}

#[test]
fn plain_concrete_counterparts_pass_for_all_ten_substitutions() {
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (ret_ty, body) in cases() {
        for (cty, tlit, olit) in substs() {
            total += 1;
            let sret = ret_ty.replace('T', cty);
            let b = subst_annotations(body, cty);
            let src = format!(
                "{PRELUDE}\nfn plain(t: {cty}, o: Option<{cty}>, b: Bool, n: Int) -> {sret} {{ {b} }}\nfn main() {{ let r = plain({tlit}, {olit}, true, 2); discard r; }}\n"
            );
            if let Err(d) = check_m2(&src) {
                failures.push(format!(
                    "plain ret={ret_ty} body={body:?} T={cty} failed {}: {} at L{}:{}",
                    d.code, d.message, d.location.line, d.location.column
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {total} plain concrete baselines failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn uncalled_templates_pass_precheck() {
    let mut rejected = Vec::new();
    for (ret_ty, body) in cases() {
        let src = format!("{}fn main() {{}}\n", template_source(ret_ty, body));
        if let Err(d) = check_m2(&src) {
            rejected.push(format!(
                "ret={ret_ty} body={body:?} rejected uncalled with {}: {} at L{}:{} help={}",
                d.code, d.message, d.location.line, d.location.column, d.help
            ));
        }
    }
    assert!(
        rejected.is_empty(),
        "{} legal templates rejected at definition:\n{}",
        rejected.len(),
        rejected.join("\n")
    );
}

#[test]
fn all_ten_copy_instantiations_pass_full_checking() {
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (ret_ty, body) in cases() {
        let base = template_source(ret_ty, body);
        for (cty, tlit, olit) in substs() {
            total += 1;
            let inst =
                format!("{base}fn main() {{ let r = gen({tlit}, {olit}, true, 2); discard r; }}\n");
            if let Err(d) = check_m2(&inst) {
                failures.push(format!(
                    "inst ret={ret_ty} body={body:?} T={cty} failed {}: {} at L{}:{} help={}",
                    d.code, d.message, d.location.line, d.location.column, d.help
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} instantiations failed out of {total}:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
