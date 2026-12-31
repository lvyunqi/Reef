//! Regression tests ensuring unit (`()`) values never escape into `T` or
//! `Option<T>` value positions during template definition-site precheck.
//!
//! Under `T: Copy`, `T` can never be `()`, so `return gu(1);`, tail `gu(1)`
//! and `Option::Some(gu(1))` are invalid regardless of what concrete `Copy`
//! type `T` is instantiated with — even when the template is never called.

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

const PRELUDE: &str = "fn u() {}\nfn gu<T: Copy>(x: T) { let k = x; }\n";

#[test]
fn unit_calls_in_t_return_and_tail_fail_e1105_even_uncalled() {
    for ret_ty in ["T", "Option<T>"] {
        for body in [
            "return u();",
            "return (u());",
            "return gu(1);",
            "return (gu(1));",
            "u()",
            "(u())",
            "gu(1)",
            "(gu(1))",
        ] {
            let src = format!(
                "{PRELUDE}fn probe<T: Copy>(x: T) -> {ret_ty} {{\n    {body}\n}}\nfn main() {{}}\n"
            );
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1105, "ret={ret_ty} body=`{body}`: {d:?}");
            assert!(
                !d.message.contains("`Int`") && !d.help.contains("`Int`"),
                "symbolic unit error must not fake an Int label: {d:?}"
            );
        }
    }
}

#[test]
fn unit_payload_in_symbolic_option_some_fails_e1105() {
    let bodies = [
        "Option::Some(u())",
        "Option::Some((u()))",
        "Option::Some(gu(1))",
        "Option::Some((gu(1)))",
    ];
    for body in bodies {
        let tail_src = format!(
            "{PRELUDE}fn probe<T: Copy>(x: T) -> Option<T> {{\n    {body}\n}}\nfn main() {{}}\n"
        );
        assert_eq!(err_m2(&tail_src).code, codes::E1105, "{body}");

        let let_src = format!(
            "{PRELUDE}fn probe<T: Copy>(x: T) -> T {{\n    let v: Option<T> = {body};\n    x\n}}\nfn main() {{}}\n"
        );
        assert_eq!(err_m2(&let_src).code, codes::E1105, "let {body}");
    }
}

#[test]
fn nested_option_t_tail_unit_call_and_symbolic_values_still_work() {
    // `Option<Option<T>>` allows `Option::None` and `Option::Some(o)` where
    // `o: Option<T>` (payload type `Option<T>` is itself non-unit); it must
    // NOT confuse `Option::Some(o)` with a unit value.
    let good = format!(
        "{PRELUDE}fn wrap<T: Copy>(o: Option<T>, x: T, b: Bool) -> Option<T> {{\n    if b {{ Option::None }} else {{ Option::Some(x) }}\n}}\nfn nested<T: Copy>(o: Option<T>) -> Option<Option<T>> {{\n    Option::Some(o)\n}}\nfn pass_t<T: Copy>(x: T) -> T {{\n    x\n}}\nfn main() {{\n    let a = wrap(Option::None, 1, true);\n    discard a;\n    discard pass_t(7);\n}}\n"
    );
    check_m2(&good).expect("non-unit Option<T> constructors and T values must remain accepted");
}

#[test]
fn template_unit_call_argument_in_symbolic_position_still_rejected() {
    // Passing a unit expression into a template call parameter still reports E1137
    // (Copy substitution) as before; this guards that our E1105 return check does
    // not leak into template call argument Copy-bound checks.
    let src = "fn gu<T: Copy>(x: T) { let k = x; }\nfn id_t<U: Copy>(v: U) -> U { v }\nfn f<T: Copy>(t: T) -> T {\n    id_t(gu(1))\n}\nfn main() {}\n";
    assert_eq!(err_m2(src).code, codes::E1137);
}
