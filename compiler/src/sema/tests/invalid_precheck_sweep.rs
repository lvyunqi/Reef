//! Negative differential sweep for template precheck vs plain `T = Int` checker.
//!
//! Each template contains a concrete (non-`T`) semantic error in a position
//! checked before any `T`-dependent mismatch, with every body line identical
//! between the template and its `T = Int` non-generic counterpart. Both must
//! report the exact same diagnostic code, line and column.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn err_m2(source: &str) -> Diagnostic {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).expect_err("expected rejection")
}

fn cases() -> Vec<(&'static str, &'static str)> {
    [
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    if 1 { t } else { t }
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    if 1 { t } else { t }
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    let mut i = 0;
    while 1 { i = i + 1; }
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    let mut i = 0;
    while 1 { i = i + 1; }
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    break;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    break;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    continue;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    continue;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    match n {
        0 => { t },
    }
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    match n {
        0 => { t },
    }
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(b: Bool, n: Int, t: T) -> T {
    let y: Int = if b { 1 };
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(b: Bool, n: Int, t: Int) -> Int {
    let y: Int = if b { 1 };
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    let k = 1;
    let k = 2;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    let k = 1;
    let k = 2;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    let n = 5;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    let n = 5;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    let k = 1;
    k = 2;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    let k = 1;
    k = 2;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    discard u();
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    discard u();
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    tag(n);
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    tag(n);
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    let a = missing_var + 1;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    let a = missing_var + 1;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    let p2 = Point(x: 1, y: 2);
    discard p2.nope;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    let p2 = Point(x: 1, y: 2);
    discard p2.nope;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    let r = res_ok(n);
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    let r = res_ok(n);
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    return;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    return;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    discard Point(nope: 1, y: 2);
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    discard Point(nope: 1, y: 2);
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(n: Int, t: T) -> T {
    n = 3;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(n: Int, t: Int) -> Int {
    n = 3;
    t
}
fn main() {}
"##,
        ),
        (
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe<T: Copy>(t: T) -> T {
    discard 1 && true;
    t
}
fn main() {}
"##,
            r##"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn u() {}
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
fn probe(t: Int) -> Int {
    discard 1 && true;
    t
}
fn main() {}
"##,
        ),
    ]
    .into_iter()
    .collect()
}

#[test]
fn concrete_errors_match_plain_t_int_code_and_location() {
    let mut failures = Vec::new();
    for (idx, (gsrc, psrc)) in cases().into_iter().enumerate() {
        let dg = err_m2(gsrc);
        let dp = err_m2(psrc);
        if dg.code != dp.code || dg.location != dp.location {
            failures.push(format!(
                "case {idx}: template {} L{}:{} ({}) vs plain {} L{}:{} ({})\n{gsrc}",
                dg.code,
                dg.location.line,
                dg.location.column,
                dg.message,
                dp.code,
                dp.location.line,
                dp.location.column,
                dp.message
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "negative sweep mismatches:\n{}",
        failures.join("\n")
    );
}
