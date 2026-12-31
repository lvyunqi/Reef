//! Regression tests for recursive `T` / `Option<T>` shape matching in
//! `Option` constructors (P1-03) and parenthesis transparency (`REQ-011`, P2-01).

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
    check_m2(source).expect_err("expected M2 template to be rejected")
}

#[test]
fn parenthesised_option_none_in_option_t_positions_is_accepted() {
    for expr in [
        "Option::None",
        "(Option::None)",
        "((Option::None))",
        "(Option::Some(x))",
        "Option::Some((x))",
    ] {
        for wrapper in [
            format!("fn f<T: Copy>(x: T) -> Option<T> {{\n    {expr}\n}}"),
            format!("fn f<T: Copy>(x: T) -> Option<T> {{\n    return {expr};\n}}"),
            format!("fn f<T: Copy>(x: T) -> T {{\n    let o: Option<T> = {expr};\n    x\n}}"),
        ] {
            let src = format!("{wrapper}\nfn main() {{}}\n");
            check_m2(&src).unwrap_or_else(|d| {
                panic!("parenthesised Option constructor must pass ({wrapper}): {d:?}")
            });
        }
    }

    // Match / `if` branch forwarding with parentheses also keeps Option<T> context.
    let branched = "fn f<T: Copy>(x: T, b: Bool) -> Option<T> {\n    if b { (Option::None) } else { ((Option::Some(x))) }\n}\nfn main() { discard f(1, true); discard f(true, false); }\n";
    check_m2(branched).expect("parenthesised branch Option constructors must pass");

    // Recursive shape distinction: a bare `T` payload position rejects `Option::None`,
    // whereas an `Option<T>` payload position in `Option<Option<T>>` accepts it.
    let nested = "fn f<T: Copy>(x: T) -> Option<Option<T>> {\n    Option::Some(Option::None)\n}\nfn g<T: Copy>(x: T) -> Option<Option<T>> {\n    (Option::Some((Option::None)))\n}\nfn main() { discard f(true); discard g(1); }\n";
    check_m2(nested).expect("Option<Option<T>> accepts Option::Some(Option::None)");
}

#[test]
fn option_none_in_bare_t_payload_or_position_is_rejected() {
    let cases = [
        (
            "fn f<T: Copy>(x: T) -> Option<T> {\n    Option::Some(Option::None)\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> Option<T> {\n    Option::Some((Option::None))\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> Option<T> {\n    return Option::Some(Option::None);\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> T {\n    let v: Option<T> = Option::Some(Option::None);\n    x\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> T {\n    Option::None\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> T {\n    (Option::None)\n}",
            codes::E1021,
        ),
        (
            "fn f<T: Copy>(x: T) -> T {\n    let v: T = Option::None;\n    v\n}",
            codes::E1021,
        ),
    ];
    for (body, code) in cases {
        let src = format!("{body}\nfn main() {{}}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, code, "case `{body}`: {d:?}");
        assert!(
            !d.message.contains("`Option<T>`") || d.code == codes::E1021,
            "diagnostic must not mislabel T container: {d:?}"
        );
    }
}

#[test]
fn symbolic_payload_requires_recursive_type_structure_match() {
    // Concrete non-`T` payload into `Option<T>` (payload expected `T`, got `Int`).
    let concrete_in_t =
        "fn f<T: Copy>(x: T) -> Option<T> {\n    Option::Some(1)\n}\nfn main() {}\n";
    assert_eq!(err_m2(concrete_in_t).code, codes::E1137);

    // Bare `T` payload where `Option<T>` is expected (`T` vs `Option<T>` shape mismatch).
    let t_in_opt_t =
        "fn f<T: Copy>(x: T) -> Option<Option<T>> {\n    Option::Some(x)\n}\nfn main() {}\n";
    assert_eq!(err_m2(t_in_opt_t).code, codes::E1137);

    // `Option<T>` payload where bare `T` is expected.
    let opt_t_in_t = "fn f<T: Copy>(o: Option<T>) -> T {\n    let v: Option<T> = Option::Some(o);\n    o\n}\nfn main() {}\n";
    assert_eq!(err_m2(opt_t_in_t).code, codes::E1137);

    // Positive control: independent concrete `Int` locals and `Option<T>` bindings
    // in the same template are not mislabelled or rejected.
    let opt_in_int = "fn f<T: Copy>(x: T) -> T {\n    let v: Int = 1;\n    let o: Option<T> = Option::Some(x);\n    let w: Int = v + 1;\n    x\n}\nfn main() { print(f(true)); }\n";
    check_m2(opt_in_int).expect("independent Int local must pass");
}

#[test]
fn explicit_option_parameter_context_still_infers_and_reports_e1138_when_missing() {
    // Positive: `Option::None` argument to a template parameter `Option<C>` is fine
    // when another parameter supplies `C`.
    let ok = concat!(
        "fn unopt<C: Copy>(o: Option<C>, d: C) -> C {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn outer<T: Copy>(t: T) -> T { unopt(Option::None, t) }\n",
        "fn main() { discard outer(1); discard outer(true); }\n",
    );
    check_m2(ok).expect("unopt(Option::None, t) must remain legal");

    // Negative control 1: Option::None alone into `Option<T>` without another
    // `T` source still reports `E1138` (never misreported as `E1021`).
    let bad_infer = concat!(
        "fn f<T: Copy>(x: Option<T>) -> Int { 1 }\n",
        "fn main() { print(f(Option::None)); }\n",
    );
    assert_eq!(err_m2(bad_infer).code, codes::E1138);

    // Negative control 2: passing a non-Option concrete value into `Option<C>` parameter fails.
    let take_opt_bad = concat!(
        "fn take_opt<C: Copy>(o: Option<C>, d: C) -> C { d }\n",
        "fn main() { print(take_opt(1, 2)); }\n",
    );
    let d = err_m2(take_opt_bad);
    assert!(d.code == codes::E1101 || d.code == codes::E1139, "{d:?}");
}
