//! Algebraic soundness and legality sweep for `T: Copy` template precheck.
//!
//! Each `(return type, body)` case is constructed to be legal under RFC 0006
//! `Copy` rules for every `T` in six substitutions (`Int`, `Bool`, `Point`,
//! `Color`, `Option<Int>`, `Option<Option<Int>>`).
//!
//! Three invariants are checked:
//! 1. Plain non-generic counterparts (with `T` replaced by each concrete type)
//!    pass `check_with_edition`, proving the case itself is valid and guarding
//!    against misconstructed test inputs.
//! 2. The `T: Copy` template passes definition-site precheck when uncalled.
//! 3. Instantiating the template for each of those `Copy` types from `main`
//!    passes full checking, so definition-site acceptance never hides an
//!    instantiation-time rejection.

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
fn id_g<A: Copy>(x: A) -> A { x }
fn wrap_u<B: Copy>(x: B) -> Option<B> { Option::Some(x) }
fn unopt<C: Copy>(o: Option<C>, d: C) -> C { match o { Option::Some(v) => { v }, Option::None => { d } } }
fn pick_d<D: Copy>(a: D, b: D, first: Bool) -> D { if first { a } else { b } }
"#;

fn substs() -> [(&'static str, &'static str, &'static str); 6] {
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
            "Option<Option<Int>>",
            "Option::Some(Option::Some(5))",
            "Option::Some(Option::Some(Option::Some(6)))",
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
        ("T", r##"t"##),
        ("T", r##"id_g(t)"##),
        ("T", r##"pick_d(t, t, b)"##),
        ("T", r##"unopt(o, t)"##),
        ("T", r##"unopt(Option::Some(t), t)"##),
        ("T", r##"unopt(if b { o } else { wrap_u(t) }, t)"##),
        ("T", r##"{ let inner_v: T = t; inner_v }"##),
        ("T", r##"if b { t } else { t }"##),
        (
            "T",
            r##"match o { Option::Some(v) => { v }, Option::None => { t } }"##,
        ),
        ("T", r##"match n { 0 => { t }, _ => { t } }"##),
        ("T", r##"unopt(wrap_u(t), t)"##),
        ("T", r##"{ let inner_v: T = id_g(t); inner_v }"##),
        ("T", r##"if b { id_g(t) } else { t }"##),
        (
            "T",
            r##"match o { Option::Some(v) => { v }, Option::None => { id_g(t) } }"##,
        ),
        ("T", r##"match n { 0 => { id_g(t) }, _ => { t } }"##),
        ("T", r##"unopt(wrap_u(id_g(t)), t)"##),
        ("T", r##"id_g(id_g(t))"##),
        ("T", r##"{ let inner_v: T = pick_d(t, t, b); inner_v }"##),
        ("T", r##"if b { pick_d(t, t, b) } else { t }"##),
        (
            "T",
            r##"match o { Option::Some(v) => { v }, Option::None => { pick_d(t, t, b) } }"##,
        ),
        ("T", r##"match n { 0 => { pick_d(t, t, b) }, _ => { t } }"##),
        ("T", r##"unopt(wrap_u(pick_d(t, t, b)), t)"##),
        ("T", r##"id_g(pick_d(t, t, b))"##),
        ("T", r##"{ let inner_v: T = unopt(o, t); inner_v }"##),
        ("T", r##"if b { unopt(o, t) } else { t }"##),
        (
            "T",
            r##"match o { Option::Some(v) => { v }, Option::None => { unopt(o, t) } }"##,
        ),
        ("T", r##"match n { 0 => { unopt(o, t) }, _ => { t } }"##),
        ("T", r##"unopt(wrap_u(unopt(o, t)), t)"##),
        ("T", r##"id_g(unopt(o, t))"##),
        (
            "T",
            r##"{ let inner_v: T = unopt(Option::Some(t), t); inner_v }"##,
        ),
        ("T", r##"if b { unopt(Option::Some(t), t) } else { t }"##),
        (
            "T",
            r##"match o { Option::Some(v) => { v }, Option::None => { unopt(Option::Some(t), t) } }"##,
        ),
        (
            "T",
            r##"match n { 0 => { unopt(Option::Some(t), t) }, _ => { t } }"##,
        ),
        ("T", r##"unopt(wrap_u(unopt(Option::Some(t), t)), t)"##),
        ("T", r##"id_g(unopt(Option::Some(t), t))"##),
        ("T", r##"{ let y: T = t; t }"##),
        ("T", r##"{ let y = wrap_u(t); discard y; t }"##),
        ("T", r##"{ discard t; t }"##),
        ("T", r##"{ discard o; t }"##),
        ("Option<T>", r##"o"##),
    ]
}

fn cases_part_1() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Option<T>", r##"wrap_u(t)"##),
        ("Option<T>", r##"Option::None"##),
        ("Option<T>", r##"Option::Some(t)"##),
        ("Option<T>", r##"Option::Some(id_g(t))"##),
        ("Option<T>", r##"Option::Some(pick_d(t, t, b))"##),
        ("Option<T>", r##"Option::Some(unopt(o, t))"##),
        ("Option<T>", r##"Option::Some(unopt(Option::Some(t), t))"##),
        (
            "Option<T>",
            r##"Option::Some(unopt(if b { o } else { wrap_u(t) }, t))"##,
        ),
        ("Option<T>", r##"{ let inner_o: Option<T> = o; inner_o }"##),
        (
            "Option<T>",
            r##"{ let inner_o: Option<T> = Option::None; inner_o }"##,
        ),
        ("Option<T>", r##"if b { o } else { Option::None }"##),
        (
            "Option<T>",
            r##"if b { Option::Some(t) } else { Option::None }"##,
        ),
        (
            "Option<T>",
            r##"match n { 0 => { o }, _ => { Option::None } }"##,
        ),
        (
            "Option<T>",
            r##"match o { Option::Some(v) => { wrap_u(v) }, Option::None => { Option::None } }"##,
        ),
        (
            "Option<T>",
            r##"match Option::Some(o) { Option::Some(inner_o) => { inner_o }, Option::None => { o } }"##,
        ),
        ("T", r##"let y: T = t; t"##),
        ("Option<T>", r##"let y: T = t; wrap_u(t)"##),
        ("Option<T>", r##"let y: T = t; o"##),
        ("T", r##"let y = wrap_u(t); discard y; t"##),
        ("Option<T>", r##"let y = wrap_u(t); discard y; wrap_u(t)"##),
        ("Option<T>", r##"let y = wrap_u(t); discard y; o"##),
        ("T", r##"discard t; t"##),
        ("Option<T>", r##"discard t; wrap_u(t)"##),
        ("Option<T>", r##"discard t; o"##),
        ("T", r##"discard o; t"##),
        ("Option<T>", r##"discard o; wrap_u(t)"##),
        ("Option<T>", r##"discard o; o"##),
        ("T", r##"let mut k = 0; k = k + 1; t"##),
        ("Option<T>", r##"let mut k = 0; k = k + 1; wrap_u(t)"##),
        ("Option<T>", r##"let mut k = 0; k = k + 1; o"##),
        ("T", r##"if b { discard t; } else { discard o; } t"##),
        (
            "Option<T>",
            r##"if b { discard t; } else { discard o; } wrap_u(t)"##,
        ),
        (
            "Option<T>",
            r##"if b { discard t; } else { discard o; } o"##,
        ),
        ("T", r##"while b { break; } t"##),
        ("Option<T>", r##"while b { break; } wrap_u(t)"##),
        ("Option<T>", r##"while b { break; } o"##),
        ("T", r##"let y = id_g(t); t"##),
        ("Option<T>", r##"let y = id_g(t); wrap_u(t)"##),
        ("Option<T>", r##"let y = id_g(t); o"##),
        ("T", r##"let p = Point(x: 1, y: 2); t"##),
    ]
}

fn cases_part_2() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Option<T>", r##"let p = Point(x: 1, y: 2); wrap_u(t)"##),
        ("Option<T>", r##"let p = Point(x: 1, y: 2); o"##),
        ("T", r##"let y: T = t; y"##),
        ("T", r##"let y: T = t; if b { y } else { t }"##),
        ("Option<T>", r##"let y: T = t; Option::Some(y)"##),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(t); y"##,
        ),
        ("T", r##"let y: T = id_g(t); y"##),
        ("T", r##"let y: T = id_g(t); if b { y } else { t }"##),
        ("Option<T>", r##"let y: T = id_g(t); Option::Some(y)"##),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(id_g(t)); y"##,
        ),
        ("T", r##"let y: T = pick_d(t, t, b); y"##),
        (
            "T",
            r##"let y: T = pick_d(t, t, b); if b { y } else { t }"##,
        ),
        (
            "Option<T>",
            r##"let y: T = pick_d(t, t, b); Option::Some(y)"##,
        ),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(pick_d(t, t, b)); y"##,
        ),
        ("T", r##"let y: T = unopt(o, t); y"##),
        ("T", r##"let y: T = unopt(o, t); if b { y } else { t }"##),
        ("Option<T>", r##"let y: T = unopt(o, t); Option::Some(y)"##),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(unopt(o, t)); y"##,
        ),
        ("T", r##"let y: T = unopt(Option::Some(t), t); y"##),
        (
            "T",
            r##"let y: T = unopt(Option::Some(t), t); if b { y } else { t }"##,
        ),
        (
            "Option<T>",
            r##"let y: T = unopt(Option::Some(t), t); Option::Some(y)"##,
        ),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(unopt(Option::Some(t), t)); y"##,
        ),
        (
            "T",
            r##"let y: T = unopt(if b { o } else { wrap_u(t) }, t); y"##,
        ),
        (
            "T",
            r##"let y: T = unopt(if b { o } else { wrap_u(t) }, t); if b { y } else { t }"##,
        ),
        (
            "Option<T>",
            r##"let y: T = unopt(if b { o } else { wrap_u(t) }, t); Option::Some(y)"##,
        ),
        (
            "Option<T>",
            r##"let mut y: Option<T> = Option::None; y = wrap_u(unopt(if b { o } else { wrap_u(t) }, t)); y"##,
        ),
        (
            "Option<T>",
            r##"let mut x: Option<Option<T>> = Option::None; x = Option::Some(o); match x { Option::Some(v) => { v }, Option::None => { o } }"##,
        ),
        (
            "Option<T>",
            r##"let x: Option<Option<T>> = Option::Some(Option::Some(t)); match x { Option::Some(v) => { v }, Option::None => { o } }"##,
        ),
        (
            "Option<T>",
            r##"let x: Option<Option<T>> = Option::Some(Option::None); match x { Option::Some(v) => { v }, Option::None => { o } }"##,
        ),
        (
            "T",
            r##"let x: Option<Option<T>> = Option::Some(o); match x { Option::Some(v) => { unopt(v, t) }, Option::None => { t } }"##,
        ),
        (
            "T",
            r##"let x: Option<Option<T>> = Option::Some(Option::None); match x { Option::Some(v) => { match v { Option::Some(w) => { w }, Option::None => { t } } }, Option::None => { t } }"##,
        ),
        (
            "T",
            r##"if b { let q: T = t; q } else { let q: T = id_g(t); q }"##,
        ),
        (
            "T",
            r##"match o { Option::Some(v) => { let q = wrap_u(v); unopt(q, t) }, Option::None => { t } }"##,
        ),
        (
            "T",
            r##"{ let a: T = { let inner_b: T = t; inner_b }; a }"##,
        ),
        (
            "Option<T>",
            r##"{ let a: Option<T> = { let inner_b: Option<T> = o; inner_b }; a }"##,
        ),
    ]
}

fn cases() -> Vec<(&'static str, &'static str)> {
    let mut v = Vec::new();
    v.extend(cases_part_0());
    v.extend(cases_part_1());
    v.extend(cases_part_2());
    v
}

#[test]
fn plain_concrete_counterparts_are_legal_for_all_subs() {
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (ret_ty, body) in cases() {
        for (cty, tlit, olit) in substs() {
            total += 1;
            let sret = ret_ty.replace('T', cty);
            let b = subst_annotations(body, cty);
            let src = format!(
                "{PRELUDE}\nfn plain(t: {cty}, o: Option<{cty}>, b: Bool, n: Int) -> {sret} {{ {b} }}\nfn main() {{ let r = plain({tlit}, {olit}, true, 0); discard r; }}\n"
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
fn legal_templates_pass_uncalled_precheck_and_all_copy_instantiations() {
    let mut precheck_rejected = Vec::new();
    let mut instantiation_failed = Vec::new();
    let mut inst_total = 0usize;
    for (ret_ty, body) in cases() {
        let uncalled = format!(
            "{PRELUDE}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int) -> {ret_ty} {{ {body} }}\nfn main() {{}}\n"
        );
        if let Err(d) = check_m2(&uncalled) {
            precheck_rejected.push(format!(
                "ret={ret_ty} body={body:?} rejected uncalled with {}: {} at L{}:{} help={}",
                d.code, d.message, d.location.line, d.location.column, d.help
            ));
            continue;
        }
        for (cty, tlit, olit) in substs() {
            inst_total += 1;
            let inst = format!(
                "{PRELUDE}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int) -> {ret_ty} {{ {body} }}\nfn main() {{ let r = gen({tlit}, {olit}, true, 0); discard r; }}\n"
            );
            if let Err(d) = check_m2(&inst) {
                instantiation_failed.push(format!(
                    "SOUNDNESS ret={ret_ty} body={body:?} T={cty}: precheck accepted uncalled, but instance failed {}: {} at L{}:{} help={}",
                    d.code, d.message, d.location.line, d.location.column, d.help
                ));
            }
        }
    }
    assert!(
        precheck_rejected.is_empty(),
        "{} legal templates rejected at definition:\n{}",
        precheck_rejected.len(),
        precheck_rejected.join("\n")
    );
    assert!(
        instantiation_failed.is_empty(),
        "{} precheck-accepted templates failed instantiation (out of {inst_total}):\n{}",
        instantiation_failed.len(),
        instantiation_failed.join("\n")
    );
}
