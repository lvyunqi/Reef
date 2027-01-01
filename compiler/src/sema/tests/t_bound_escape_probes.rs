//! Escape probes for `T: Copy` bound rules at definition time (RFC 0006 step 10).
//!
//! Each template hides a forbidden use of `T` (arithmetic, comparison, `print`,
//! boolean condition, `match` scrutinee, unary `!`, `?`, or binding/passing `T`
//! where a concrete non-`T` type is required) inside nested blocks, calls or
//! branch tails. Per RFC 0006, each must report `E1137` at definition time
//! even when uncalled and even if `T = Int` instantiation would type-check.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn err_m2(source: &str) -> Diagnostic {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2)
        .expect_err("expected E1137 at definition")
}

const PRELUDE: &str = r#"record Point { x: Int, y: Int }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_pt(p: Point) -> Int { p.x }
fn make_int() -> Int { 7 }
fn id_u<U: Copy>(x: U) -> U { x }
fn two_u<U: Copy>(a: U, b: U) -> U { a }
"#;

fn templates() -> Vec<&'static str> {
    [
        r##"fn probe<T: Copy>(t: T) -> Int { { let k = 1; k + ({ let m = t; m } * 0) } }"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Int { match n { 0 => { take_int({ t }) }, _ => { 0 } } }"##,
        r##"fn probe<T: Copy>(t: T, b: Bool) -> Int { take_int(if { t } { 1 } else { 0 }) }"##,
        r##"fn probe<T: Copy>(t: T) -> T { { print(({ t })); } t }"##,
        r##"fn probe<T: Copy>(t: T, b: Bool) -> T { let mut i = 0; while b && !( { t } ) { i = i + 1; } t }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { let x: Int = { { { t } } }; x + 1 }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { let mut x: Int = 0; { x = { t }; } x }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { let o: Option<Int> = Option::Some({ t }); match o { Option::Some(v) => { v }, Option::None => { 0 } } }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { take_pt(Point(x: ({ t }), y: 1)) }"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Int { match ({ t }) == n { true => { 1 }, false => { 0 } } }"##,
        r##"fn probe<T: Copy>(a: T, b: T) -> Bool { a == b }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { take_int(match t { 1 => { 2 }, _ => { 3 } }) }"##,
        r##"fn probe<T: Copy>(t: T) -> Int { discard ({ t })?; 0 }"##,
        r##"fn probe<T: Copy>(t: T, b: Bool) -> Int { if b { (t) } else { ((t)) } }"##,
        r##"fn mix_sig<U: Copy>(u: U, n: Int) -> U { u }
fn probe<T: Copy>(t: T) -> T { mix_sig(t, t) }"##,
        r##"fn probe<T: Copy>(t: T, o: Option<T>) -> Option<Int> { Option::Some(match o { Option::Some(v) => { v }, Option::None => { t } }) }"##,
    ]
    .into_iter()
    .collect()
}

#[test]
fn forbidden_t_uses_in_nested_positions_report_e1137_uncalled() {
    let mut failures = Vec::new();
    for (idx, tmpl) in templates().iter().enumerate() {
        let src = format!("{PRELUDE}{tmpl}\nfn main() {{}}\n");
        let d = err_m2(&src);
        if d.code != codes::E1137 {
            failures.push(format!(
                "case {idx} uncalled got {} L{}:{} ({}) instead of E1137\n{src}",
                d.code, d.location.line, d.location.column, d.message
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "uncalled escape failures:\n{}",
        failures.join("\n")
    );
}
