//! Extended `E1137` escape probes verifying that forbidden `T` uses report
//! `E1137` at definition time (uncalled) with the exact same diagnostic fields
//! when instantiated from `main` with both `Int` and `Bool` (never deferred to
//! instantiation-time `E1101`/`E1104` or missed when uncalled).
//!
//! Each case's `T = Int` or `T = Bool` non-generic counterpart (where the
//! relevant rule allows the concrete type) passes `check_with_edition`,
//! confirming the only reason the template fails is the `Copy` bound rule.

use crate::diag::{Diagnostic, codes};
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
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_pt(p: Point) -> Int { p.x }
fn non_t_two(x: Int, y: Int) -> Int { x + y }
"#;

fn cases() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { t + 1 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { t + 1 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { 1 + t }"#,
            r#"fn probe(t: Int, n: Int) -> Int { 1 + t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { t - t }"#,
            r#"fn probe(t: Int, n: Int) -> Int { t - t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { t * 2 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { t * 2 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { t / 2 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { t / 2 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { t % 2 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { t % 2 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t < t }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t < t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t <= 1 }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t <= 1 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t > n }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t > n }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t >= 2 }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t >= 2 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t == t }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t == t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t != t }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t != t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t == 1 }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { t == 1 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { 1 == t }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { 1 == t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { -t }"#,
            r#"fn probe(t: Int, n: Int) -> Int { -t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { !t }"#,
            r#"fn probe(t: Int, n: Int) -> Bool { !(t != 0) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { t && true }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { t && true }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { false || t }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { false || t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> T { if t { t } else { t } }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { if t { true } else { false } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> T { while t { break; } t }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { while t { break; } t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> T { match t { 0 => { t }, _ => { t } } }"#,
            r#"fn probe(t: Int, n: Int) -> Int { match t { 0 => { t }, _ => { t } } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> T { print(t); t }"#,
            r#"fn probe(t: Int, n: Int) -> Int { print(t); t }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { print(t); 0 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { print(t); 0 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { take_int(t) }"#,
            r#"fn probe(t: Int, n: Int) -> Int { take_int(t) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { take_bool(t) }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { take_bool(t) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { take_pt(Point(x: t, y: 1)) }"#,
            r#"fn probe(t: Int, n: Int) -> Int { take_pt(Point(x: t, y: 1)) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Point { Point(x: 1, y: t) }"#,
            r#"fn probe(t: Int, n: Int) -> Point { Point(x: 1, y: t) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { let x: Bool = t; x }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { let x: Bool = t; x }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { let mut x: Int = 0; x = t; x }"#,
            r#"fn probe(t: Int, n: Int) -> Int { let mut x: Int = 0; x = t; x }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Bool { let mut x: Bool = false; x = t; x }"#,
            r#"fn probe(t: Bool, n: Int) -> Bool { let mut x: Bool = false; x = t; x }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T, n: Int) -> Int { let o: Option<Int> = Option::Some(t); 1 }"#,
            r#"fn probe(t: Int, n: Int) -> Int { let o: Option<Int> = Option::Some(t); 1 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Point { Point(x: t, y: 1) }"#,
            r#"fn probe(t: Int) -> Point { Point(x: t, y: 1) }"#,
        ),
        (
            r#"fn probe<T: Copy>(o: Option<T>) -> Int { match o { Option::Some(v) => { take_int(v) }, Option::None => { 0 } } }"#,
            r#"fn probe(o: Option<Int>) -> Int { match o { Option::Some(v) => { take_int(v) }, Option::None => { 0 } } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Int { match Option::Some(t) { Option::Some(v) => { take_int(v) }, Option::None => { 0 } } }"#,
            r#"fn probe(t: Int) -> Int { match Option::Some(t) { Option::Some(v) => { take_int(v) }, Option::None => { 0 } } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Bool { if true { if t { true } else { false } } else { false } }"#,
            r#"fn probe(t: Bool) -> Bool { if true { if t { true } else { false } } else { false } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Int { let f: Bool = t == t; if f { 1 } else { 0 } }"#,
            r#"fn probe(t: Int) -> Int { let f: Bool = t == t; if f { 1 } else { 0 } }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Int { non_t_two(t, 1) }"#,
            r#"fn probe(t: Int) -> Int { non_t_two(t, 1) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Int { non_t_two(1, { let x = t; x }) }"#,
            r#"fn probe(t: Int) -> Int { non_t_two(1, { let x = t; x }) }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Int { { let a = 1; a + t } + 2 }"#,
            r#"fn probe(t: Int) -> Int { { let a = 1; a + t } + 2 }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> T { let a = t + 0; a }"#,
            r#"fn probe(t: Int) -> Int { let a = t + 0; a }"#,
        ),
        (
            r#"fn probe<T: Copy>(t: T) -> Option<T> { Option::Some(if t { t } else { t }) }"#,
            r#"fn probe(t: Bool) -> Option<Bool> { Option::Some(if t { true } else { false }) }"#,
        ),
    ]
}

fn fmt(d: &Diagnostic) -> String {
    format!(
        "{} L{}:{} | {} | {} | {}",
        d.code, d.location.line, d.location.column, d.message, d.reason, d.help
    )
}

#[test]
fn plain_counterparts_with_concrete_substitution_are_valid() {
    let mut failures = Vec::new();
    for (_, plain_fn) in cases() {
        let src = format!("{PRELUDE}{plain_fn}\nfn main() {{}}\n");
        if let Err(d) = check_m2(&src) {
            failures.push(format!(
                "plain counterpart failed {} L{}:{}: {} | {plain_fn}",
                d.code, d.location.line, d.location.column, d.message
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} plain baselines failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn t_bound_violations_report_e1137_at_definition_with_stable_fields() {
    let mut failures = Vec::new();
    for (tmpl, _) in cases() {
        let uncalled_src = format!("{PRELUDE}{tmpl}\nfn main() {{}}\n");
        let d_unc = match check_m2(&uncalled_src) {
            Ok(()) => {
                failures.push(format!("uncalled ACCEPTED forbidden template: {tmpl}"));
                continue;
            }
            Err(d) => d,
        };
        if d_unc.code != codes::E1137 {
            failures.push(format!(
                "uncalled got {} instead of E1137 at L{}:{}: {} | {tmpl}",
                d_unc.code, d_unc.location.line, d_unc.location.column, d_unc.message
            ));
            continue;
        }
        let base = fmt(&d_unc);
        let calls = if tmpl.contains("o: Option<T>") {
            vec!["let r = probe(Option::Some(1)); discard r;".to_string()]
        } else if tmpl.contains("-> T") && tmpl.contains("if t {")
            || tmpl.contains("while t")
            || tmpl.contains("Option::Some(if t")
        {
            vec![
                "let r = probe(true, 2); discard r;".to_string(),
                "let r = probe(1, 2); discard r;".to_string(),
            ]
        } else {
            vec![
                "let r = probe(1, 2); discard r;".to_string(),
                "let r = probe(true, 2); discard r;".to_string(),
            ]
        };
        for call in calls {
            let main_call = if tmpl.contains("(t: T)") || tmpl.contains("(o: Option<T>") {
                call.replace(", 2", "")
            } else {
                call
            };
            let called_src = format!("{PRELUDE}{tmpl}\nfn main() {{ {main_call} }}\n");
            match check_m2(&called_src) {
                Ok(()) => failures.push(format!(
                    "called ACCEPTED forbidden template: {tmpl} via {main_call}"
                )),
                Err(d) => {
                    if fmt(&d) != base {
                        failures.push(format!(
                            "field drift when called ({main_call}) for {tmpl}:\n  uncalled: {base}\n  called:   {}",
                            fmt(&d)
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} escape determinism failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
