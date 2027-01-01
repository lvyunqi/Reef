//! Precheck parity tests for calls between `Copy`-bounded templates.
//!
//! Covers `Option<U>` arguments receiving `Option::None` while sibling
//! arguments (`U` or `Option<U>`) fix the substitution, including symbolic
//! caller-`T` substitutions (`U = T`), nested `Option<Option<U>>` and
//! same-named `<T: Copy>` callee type parameters.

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

const PRELUDE: &str = r#"fn id_u<U: Copy>(x: U) -> U { x }
fn pick_a<U: Copy>(a: U, b: U) -> U { a }
fn pick_o<U: Copy>(o: Option<U>, d: U) -> U { match o { Option::Some(v) => { v }, Option::None => { d } } }
fn wrap_o<U: Copy>(o: Option<U>) -> Option<U> { o }
fn wrap_oo<U: Copy>(o: Option<Option<U>>) -> Option<Option<U>> { o }
fn nest_same<T: Copy>(t: T, o: Option<T>) -> Option<T> { if true { o } else { Option::Some(t) } }
fn three_u<U: Copy>(a: Option<U>, b: Option<U>, d: U) -> U {
    match a {
        Option::Some(v) => { v },
        Option::None => {
            match b { Option::Some(w) => { w }, Option::None => { d } }
        },
    }
}
fn id_t<T: Copy>(x: T) -> T { x }
"#;

fn cases() -> Vec<(&'static str, &'static str)> {
    [
        (r##"fn probe<T: Copy>(t: T, o: Option<T>) -> T { pick_o(Option::None, t) }"##, r##"fn main() { print(probe(3, Option::Some(4))); print(probe(true, Option::None)); }"##),
        (r##"fn probe<T: Copy>(t: T) -> T { three_u(Option::None, Option::None, t) }"##, r##"fn main() { print(probe(5)); print(probe(true)); }"##),
        (r##"fn probe<T: Copy>(t: T, o: Option<T>) -> T { three_u(o, Option::None, t) }"##, r##"fn main() { print(probe(5, Option::Some(8))); print(probe(true, Option::None)); }"##),
        (r##"fn probe<T: Copy>(t: T, o: Option<T>) -> T { let r = wrap_o(o); let n = match r { Option::Some(v) => { id_u(v) }, Option::None => { t } }; match nest_same(n, r) { Option::Some(v) => { v }, Option::None => { t } } }"##, r##"fn main() { print(probe(3, Option::Some(4))); print(probe(true, Option::None)); }"##),
        (r##"fn probe<T: Copy>(t: T, oo: Option<Option<T>>) -> T { let r = wrap_oo(oo); match r { Option::Some(inner) => { match inner { Option::Some(v) => { v }, Option::None => { t } } }, Option::None => { t } } }"##, r##"fn main() { print(probe(3, Option::Some(Option::Some(7)))); print(probe(true, Option::None)); }"##),
        (r##"fn down<T: Copy>(t: T, n: Int) -> T { if n <= 0 { return t; } let inner = id_t(down(t, n - 1)); inner }
fn probe<T: Copy>(t: T) -> T { down(t, 3) }"##, r##"fn main() { print(probe(11)); print(probe(false)); }"##),
    ]
    .into_iter()
    .collect()
}

#[test]
fn template_to_template_calls_pass_when_uncalled() {
    for (idx, (tmpl, _)) in cases().into_iter().enumerate() {
        // For the combined template set, omit `fn probe` collisions by keeping one probe at a time.
        let src = format!("{PRELUDE}{tmpl}\nfn main() {{}}\n");
        check_m2(&src).unwrap_or_else(|d| {
            panic!(
                "case {idx} uncalled rejected: {} L{}:{} {}\n{src}",
                d.code, d.location.line, d.location.column, d.message
            )
        });
    }
}

#[test]
fn template_to_template_calls_pass_when_instantiated() {
    for (idx, (tmpl, main)) in cases().into_iter().enumerate() {
        let src = format!("{PRELUDE}{tmpl}\n{main}\n");
        check_m2(&src).unwrap_or_else(|d| {
            panic!(
                "case {idx} instantiated rejected: {} L{}:{} {}\n{src}",
                d.code, d.location.line, d.location.column, d.message
            )
        });
    }
}
