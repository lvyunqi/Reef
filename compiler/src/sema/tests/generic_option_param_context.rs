//! Regression tests for deferred `E1021` call arguments on bare type-parameter
//! parameter slots when another argument fixes that parameter to an `Option`.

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

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected")
}

const PRE: &str = concat!(
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A {\n",
    "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
    "}\n",
    "fn first<A: Copy>(x: A, y: A) -> A { x }\n",
);

#[test]
fn nested_none_argument_passes_when_peer_fixes_type_param_to_option() {
    // Plain caller parity controls.
    let plain = format!(
        "{PRE}fn o_none_int() -> Option<Int> {{ Option::None }}\nfn main() {{\n    discard unopt(Option::Some(Option::None), Option::Some(1));\n    discard unopt(Option::Some(Option::None), Option::Some(o_none_int()));\n}}\n"
    );
    check_m2(&plain).expect("plain caller nested Option::None must pass");

    for body in [
        "let q: Option<Option<T>> = unopt(Option::Some(Option::None), Option::Some(o)); q",
        "unopt(Option::Some(Option::None), Option::Some(o))",
        "return unopt(Option::Some(Option::None), Option::Some(o));",
        "unopt(Option::Some((Option::None)), Option::Some(o))",
        "unopt((Option::Some(Option::None)), Option::Some(o))",
        "unopt(Option::None, Option::Some(o))",
        "let q = unopt(Option::Some(Option::None), Option::Some(o)); q",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> Option<Option<T>> {{ {body} }}\nfn main() {{\n    discard outer(1, Option::Some(2));\n    discard outer(true, Option::None);\n    discard outer(1, Option::None);\n}}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("template body must pass ({body}): {d:?}"));
    }

    // Second argument's Option::None resolved via A = Option<T> inferred from
    // first argument Option::Some(o) (which is Option<Option<T>> -> A = Option<T>):
    // unopt returns A = Option<T>, matching an -> Option<T> outer function.
    let ok_ret = format!(
        "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> Option<T> {{ unopt(Option::Some(o), Option::None) }}\nfn main() {{\n    discard outer(1, Option::Some(2));\n    discard outer(true, Option::None);\n}}\n"
    );
    check_m2(&ok_ret).expect("unopt(Option::Some(o), Option::None) -> Option<T> must pass");
}

#[test]
fn deferred_none_still_reports_e1021_when_param_is_not_option() {
    for body in [
        "unopt(o, Option::None)",
        "unopt(Option::Some(t), Option::None)",
        "unopt(Option::Some(1), Option::None)",
        "first(t, Option::None)",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> T {{ {body} }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1021, "body={body}: {d:?}");
    }

    // Parameter shape mismatch (passing bare t: T where Option<A> is written)
    // keeps E1139 just like plain substitutions.
    let shape =
        format!("{PRE}fn outer<T: Copy>(t: T) -> T {{ unopt(t, Option::None) }}\nfn main() {{}}\n");
    assert_eq!(err_m2(&shape).code, codes::E1139);

    // Concrete non-Option instantiation still rejects Option::None after monomorphization.
    let concrete_main =
        format!("{PRE}fn main() {{ let x: Int = unopt(Option::Some(1), Option::None); }}\n");
    let dc = err_m2(&concrete_main);
    assert_eq!(dc.code, codes::E1021, "{dc:?}");
}

#[test]
fn deferred_none_still_reports_e1138_when_type_param_cannot_be_inferred() {
    for body in [
        "unopt(Option::Some(Option::None), Option::None)",
        "first(Option::None, Option::None)",
        "unopt(Option::None, Option::None)",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> Int {{ let a = {body}; let b = a; 1 }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1138, "body={body}: {d:?}");

        let plain = format!("{PRE}fn main() {{ let a = {body}; let b = a; }}\n");
        let dp = err_m2(&plain);
        assert_eq!(dp.code, codes::E1138, "plain body={body}: {dp:?}");
    }
}

#[test]
fn non_e1021_deferrals_and_outer_shape_mismatches_are_unchanged() {
    // Outer return type is bare T: unopt(Option::Some(o), Option::None) returns
    // Option<T>, which still fails the outer T shape rule (E1137) at definition.
    let src = format!(
        "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> T {{ unopt(Option::Some(o), Option::None) }}\nfn main() {{}}\n"
    );
    let d = err_m2(&src);
    assert_eq!(d.code, codes::E1137, "{d:?}");

    // Inner non-contextual errors in a deferred argument are never swallowed.
    let inner_err = format!(
        "{PRE}fn outer<T: Copy>(t: T) -> T {{ first(Option::None, missing_var) }}\nfn main() {{}}\n"
    );
    assert_eq!(err_m2(&inner_err).code, codes::E1001);
}
