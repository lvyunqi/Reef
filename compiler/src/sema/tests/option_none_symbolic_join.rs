//! Regression tests for symbolic `Option::None` branch-tail shape agreement
//! and bare type-parameter call argument context (definition-site precheck).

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
    check_m2(source).expect_err("expected template to be rejected at definition")
}

const PRE: &str = concat!(
    "fn unopt<A: Copy>(o: Option<A>, d: A) -> A {\n",
    "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
    "}\n",
    "fn id_g<U: Copy>(v: U) -> U { v }\n",
);

#[test]
fn option_none_tail_and_t_branch_in_option_t_rejected_with_e1137() {
    let bodies = [
        "if b { Option::None } else { t }",
        "if b { t } else { Option::None }",
        "(if b { (Option::None) } else { (t) })",
        "if b { let x: Int = 1; Option::None } else { t }",
        "match o { Option::Some(v) => { Option::None }, Option::None => { t } }",
        "match o { Option::Some(v) => { Option::None }, Option::None => { 1 } }",
        "match o { Option::Some(v) => { t }, Option::None => { Option::None } }",
    ];
    for body in &bodies {
        let wrappers = [
            format!(
                "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> {{ {body} }}\nfn main() {{}}\n"
            ),
            format!(
                "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> {{ return {body}; }}\nfn main() {{}}\n"
            ),
            format!(
                "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> {{ let v: Option<T> = {body}; v }}\nfn main() {{}}\n"
            ),
        ];
        for src_body in &wrappers {
            let src = format!("{PRE}{src_body}");
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1137, "body={body}, src={src}: {d:?}");
            assert!(
                !d.message.contains("__mono_") && !d.help.contains("__mono_"),
                "no mangled names in diagnostic: {d:?}"
            );
        }
    }
}

#[test]
fn legal_option_symbolic_branch_combinations_still_pass() {
    let cases = [
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> { if b { Option::None } else { o } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> { if b { Option::None } else { Option::Some(t) } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> { match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::None } } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> { if b { return o; } else { Option::None } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<T> { if b { Option::None } else { return o; } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<Option<T>> { Option::Some(Option::None) }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> Option<Option<T>> { if b { Option::None } else { Option::Some(Option::Some(t)) } }",
        "fn f<T: Copy>(t: T, o: Option<T>, b: Bool) -> T { match o { Option::Some(v) => { v }, Option::None => { t } } }",
    ];
    for body in &cases {
        let src = format!(
            "{PRE}{body}\nfn main() {{ discard f(1, Option::None, true); discard f(true, Option::None, false); }}\n"
        );
        check_m2(&src).unwrap_or_else(|d| panic!("legal template must pass: {body}\n{d:?}"));
    }
}

#[test]
fn bare_option_none_in_bare_template_parameter_defers_to_e1138_or_reports_e1021() {
    for body in [
        "unopt(o, Option::None)",
        "unopt(o, (Option::None))",
        "return unopt(o, Option::None);",
    ] {
        let src = format!(
            "{PRE}fn outer<T: Copy>(t: T, o: Option<T>) -> T {{ {body} }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1021, "body={body}: {d:?}");
    }

    let ok = format!(
        "{PRE}fn outer<T: Copy>(t: T) -> T {{ unopt(Option::None, t) }}\nfn main() {{ print(outer(1)); print(outer(true)); }}\n"
    );
    check_m2(&ok).expect("unopt(Option::None, t) must remain legal");

    let bad_infer = format!(
        "{PRE}fn outer<T: Copy>(t: T) -> Int {{ let a = id_g(Option::None); 1 }}\nfn main() {{}}\n"
    );
    assert_eq!(err_m2(&bad_infer).code, codes::E1138, "{bad_infer}");

    let plain_none = format!("{PRE}fn main() {{ print(id_g(Option::None)); }}\n");
    assert_eq!(err_m2(&plain_none).code, codes::E1138, "{plain_none}");
}
