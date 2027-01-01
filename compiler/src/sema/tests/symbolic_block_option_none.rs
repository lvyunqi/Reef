//! Regression tests for `Option::None` inside value blocks and branch tails in
//! symbolic `T`-dependent positions (`-> Option<T>`, `let v: Option<T>`, `return`).
//!
//! Value blocks and `if`/`match` in `Context::SymbolicParam` must run on the
//! symbolic branch walker (which carries `opt_inner` to every branch tail) rather
//! than being handed verbatim to `PlainBridge`, which treats an untyped block tail
//! as `Context::Value` and rejects bare `Option::None` with a false `E1021`.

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

const PRE: &str = concat!("fn u() {}\n", "fn gu<T: Copy>(x: T) { let k = x; }\n");

#[test]
fn option_none_in_block_and_branch_tails_accepts_every_instantiation() {
    let bodies = [
        "{ let z = 1; Option::None }",
        "{ { let z = 1; (Option::None) } }",
        "return { let z = 1; Option::None };",
        "if b { { let z = 1; Option::None } } else { o }",
        "if b { o } else { { Option::None } }",
        "match o { Option::Some(v) => { { Option::Some(v) } }, Option::None => { { let z = 1; Option::None } } }",
        "match o { Option::Some(v) => { { Option::None } }, Option::None => { { o } } }",
    ];
    for body in bodies {
        let src = format!(
            "{PRE}fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> {{ {body} }}\nfn main() {{ discard f(1, Option::None, true); discard f(true, Option::Some(true), false); discard f(p_pt(), Option::None, true); }}\nfn p_pt() -> Int {{ 9 }}\n"
        );
        ok_m2(&src);
        // Also verify uncalled template passes definition precheck.
        let uncalled = format!(
            "{PRE}fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> {{ {body} }}\nfn main() {{}}\n"
        );
        ok_m2(&uncalled);
    }

    // Annotated `let` initializer with a block tail `Option::None`.
    ok_m2(concat!(
        "fn u() {}\n",
        "fn f<T: Copy>(t: T) -> T {\n",
        "    let v: Option<T> = { let z = 1; Option::None };\n",
        "    discard v;\n",
        "    t\n",
        "}\nfn main() { print(f(7)); print(f(true)); }\n"
    ));

    // Nested `Option<Option<T>>` block tail `Option::None`.
    ok_m2(
        "fn f<T: Copy>(t: T, b: Bool) -> Option<Option<T>> { if b { { Option::None } } else { Option::Some(Option::Some(t)) } }\nfn main() { discard f(1, true); discard f(true, false); }\n",
    );
}

#[test]
fn bare_t_positions_reject_block_wrapped_option_none_with_e1021() {
    for body in [
        "{ let z = 1; Option::None }",
        "return { Option::None };",
        "if b { { Option::None } } else { t }",
        "match o { Option::Some(v) => { v }, Option::None => { { Option::None } } }",
    ] {
        let src = format!(
            "{PRE}fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> T {{ {body} }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1021, "body={body}: {d:?}");
    }
    // Bare `T` inside `Option::Some` payload block must still reject `Option::None`.
    let payload = format!(
        "{PRE}fn f<T: Copy>(t: T) -> Option<T> {{ Option::Some({{ let z = 1; Option::None }}) }}\nfn main() {{}}\n"
    );
    assert_eq!(err_m2(&payload).code, codes::E1021);
}

#[test]
fn mixed_option_none_block_and_t_branch_report_e1137_at_definition() {
    for body in [
        "if b { { let z = 1; Option::None } } else { t }",
        "if b { t } else { { let z = 1; Option::None } }",
        "match o { Option::Some(v) => { { Option::None } }, Option::None => { t } }",
        "if b { { Option::None } } else { { n } }",
    ] {
        let sig = if body.contains("n") {
            "fn f<T: Copy>(t: T, o: Option<T>, b: Bool, n: Int) -> Option<T>"
        } else {
            "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T>"
        };
        for tail_wrap in [format!("{body}"), format!("return {body};")] {
            let src = format!("{PRE}{sig} {{ {tail_wrap} }}\nfn main() {{}}\n");
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1137, "body={body} wrap={tail_wrap}: {d:?}");
        }
    }
}

#[test]
fn unit_values_in_symbolic_blocks_and_branches_still_fail_e1105() {
    for rt in ["T", "Option<T>"] {
        for body in [
            "{ }",
            "{ u(); }",
            "u()",
            "gu(1)",
            "if b { u() } else { t }",
            "if b { t } else { { u(); } }",
            "match o { Option::Some(v) => { v }, Option::None => { u() } }",
            "return { u() };",
        ] {
            // For `-> Option<T>` where `else { t }` mismatches T vs Option<T>,
            // use symbolic-compatible sibling expressions to isolate unit checks.
            let adj = body
                .replace("{ t }", "{ o }")
                .replace("=> { v }", "=> { o }");
            let body = if rt == "T" {
                // For `-> T`, branches returning `t`/`v` are symbolic T (not unit).
                body.to_string()
            } else {
                adj
            };
            let src = format!(
                "{PRE}fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> {rt} {{ {body} }}\nfn main() {{}}\n"
            );
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1105, "rt={rt} body={body}: {d:?}");
            assert!(
                !d.message.contains("`Int`") && !d.help.contains("`Int`"),
                "no Int placeholder label: {d:?}"
            );
        }
    }
}
