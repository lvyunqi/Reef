//! Regression tests for `Option::None` branch tails whose `Option` container
//! context is established by a sibling branch of the same `if`/`match` value
//! inside an outer symbolic type-parameter position (such as a generic `U`
//! parameter of a template call).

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

fn ok_m2(source: &str) {
    if let Err(d) = check_m2(source) {
        panic!(
            "expected M2 program to check, got {} at L{}:{}: {} | help={}\n{source}",
            d.code, d.location.line, d.location.column, d.message, d.help
        );
    }
}

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected at definition")
}

const PRE: &str = concat!(
    "fn id_t<U: Copy>(x: U) -> U { x }\n",
    "fn unopt<U: Copy>(o: Option<U>, d: U) -> U {\n",
    "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
    "}\n"
);

#[test]
fn sibling_option_branch_supplies_container_context_for_option_none() {
    for body in [
        "let v = id_t(if b { o } else { Option::None }); t",
        "let v = id_t(if b { { let z = 1; o } } else { Option::None }); t",
        "let v = id_t(match o { Option::Some(w) => { o }, Option::None => { Option::None } }); t",
        "let v: Option<T> = id_t(if b { o } else { (Option::None) }); t",
        "let q: Option<T> = if b { o } else { Option::None }; t",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, o: Option<T>, b: Bool) -> T {{ {body} }}\nfn main() {{ print(outer(1, Option::Some(2), true)); print(outer(true, Option::None, false)); discard outer(Point(x: 3, y: 4), Option::None, true); }}\nrecord Point {{ x: Int, y: Int }}\n"
        );
        ok_m2(&src);
    }

    // Concrete non-`T` `Option` sibling in a generic `U` call argument.
    let plain_opt = format!(
        "{PRE}fn outer<T: Copy>(t: T, b: Bool) -> T {{ let v = id_t(if b {{ Option::Some(5) }} else {{ Option::None }}); t }}\nfn main() {{ print(outer(1, true)); }}\n"
    );
    ok_m2(&plain_opt);
}

#[test]
fn plain_caller_equivalent_is_accepted() {
    let src = "fn id_t<U: Copy>(x: U) -> U { x }\nfn outer(o: Option<Int>, b: Bool) -> Int {\n    let v = id_t(if b { o } else { Option::None });\n    1\n}\nfn main() { print(outer(Option::Some(1), true)); }\n";
    ok_m2(src);
}

#[test]
fn bare_t_sibling_still_does_not_give_option_container_context() {
    // `t: T` is a bare `T` branch (not an `Option` container), so `Option::None`
    // in the sibling branch still lacks an `Option` element context (`E1021`)
    // per #643 when the surrounding position is bare `T`.
    for body in [
        "if b { t } else { Option::None }",
        "if b { Option::None } else { t }",
    ] {
        let src =
            format!("{PRE}fn outer<T: Copy>(t: T, b: Bool) -> T {{ {body} }}\nfn main() {{}}\n");
        assert_eq!(err_m2(&src).code, codes::E1021, "{body}");
    }
    let leading_none = format!(
        "{PRE}fn outer<T: Copy>(o: Option<T>, b: Bool) -> T {{ let v = id_t(if b {{ Option::None }} else {{ o }}); t }}\nfn main() {{}}\n"
    );
    assert_eq!(err_m2(&leading_none).code, codes::E1138);

    // Outer `-> T` with an `Option<T>` `if` expression is still rejected by the
    // position type fit (never accepted as `T`).
    let ret_t = format!(
        "{PRE}fn outer<T: Copy>(o: Option<T>, b: Bool) -> T {{ if b {{ o }} else {{ Option::None }} }}\nfn main() {{}}\n"
    );
    assert_eq!(err_m2(&ret_t).code, codes::E1137);
}
