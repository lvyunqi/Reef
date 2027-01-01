//! Differential parity tests for `E1009` (shadowing) and `E1106`
//! (immutable assignment) between template definition precheck and the
//! ordinary `Checker` (RFC 0007 REQ-005).
//!
//! A `match` payload binding may hide a parameter of the same name, and an
//! inner-block `let` then hides that non-parameter payload binding — which is
//! allowed by the ordinary checker. Template precheck previously scanned *all*
//! outer frames for a parameter and falsely rejected the inner `let` with `E1009`.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "variant Color { Red, Green(Int) }\n",
);

fn assert_precheck_and_instances_ok(body: &str) {
    let def_src = format!(
        "{PRE}fn gen<T: Copy>(x: T, t: T, o: Option<T>, b: Bool) -> Int {{ {body} }}\nfn main() {{}}\n"
    );
    check_m2(&def_src)
        .unwrap_or_else(|d| panic!("template precheck rejected valid program: {d:?}"));
    for (rep, arg_x, arg_o) in [
        ("Int", "1", "Option::Some(2)"),
        ("Bool", "true", "Option::Some(false)"),
        (
            "Point",
            "Point(x: 1, y: 2)",
            "Option::Some(Point(x: 3, y: 4))",
        ),
    ] {
        // Real calls in main trigger monomorphization, running the ordinary checker:
        let main_src = format!(
            "{PRE}fn gen<T: Copy>(x: T, t: T, o: Option<T>, b: Bool) -> Int {{ {body} }}\nfn main() {{ discard gen({arg_x}, {arg_x}, {arg_o}, true); }}\n"
        );
        check_m2(&main_src).unwrap_or_else(|d| {
            panic!("real monomorphization ({rep}) rejected valid body: {d:?}\nbody={body}")
        });
    }
}

#[test]
fn inner_let_after_payload_binding_hid_parameter_is_accepted_like_checker() {
    assert_precheck_and_instances_ok(
        "match o { Option::Some(x) => { { let x = 1; print(x); } 10 }, Option::None => { 0 } }",
    );
}

#[test]
fn nested_blocks_after_payload_parameter_shadow_are_accepted_across_loops_and_ifs() {
    assert_precheck_and_instances_ok(
        "let mut k = 0; match o { Option::Some(x) => { while k < 1 { { let x = 2; discard x; } k = k + 1; } if k == 1 { { let x = 3; discard x; } } k }, Option::None => { 0 } }",
    );
    assert_precheck_and_instances_ok(
        "match o { Option::Some(x) => { match Option::Some(x) { Option::Some(y) => { { let x = 5; discard y; discard x; } 1 }, Option::None => { 0 } } }, Option::None => { 0 } }",
    );
}

#[test]
fn inner_let_shadowing_outer_non_parameter_local_remains_allowed() {
    assert_precheck_and_instances_ok("{ let v = 1; { let v = 2; discard v; } v }");
    assert_precheck_and_instances_ok(
        "match o { Option::Some(v) => { { let v = 2; v } + 1 }, Option::None => { 0 } }",
    );
}

#[test]
fn direct_parameter_shadowing_still_reports_e1009_shadowed_parameter() {
    let src =
        format!("{PRE}fn gen<T: Copy>(x: T) -> Int {{ {{ let x = 1; x }} }}\nfn main() {{}}\n");
    let d = check_m2(&src).expect_err("direct shadow of parameter x must fail");
    assert_eq!(d.code, codes::E1009);
    assert!(d.message.contains("shadows a parameter"), "{d:?}");

    let nested = format!(
        "{PRE}fn gen<T: Copy>(x: T) -> Int {{ if true {{ {{ let x = 1; discard x; }} }} 0 }}\nfn main() {{}}\n"
    );
    let d2 = check_m2(&nested).expect_err("nested shadow of parameter x must fail");
    assert_eq!(d2.code, codes::E1009);
    assert!(d2.message.contains("shadows a parameter"), "{d2:?}");
}

#[test]
fn payload_binding_duplicate_let_in_same_arm_block_still_reports_e1009_duplicate() {
    for body in [
        "match o { Option::Some(v) => { let v = 1; v }, Option::None => { 0 } }",
        "match o { Option::Some(x) => { let x = 1; 0 }, Option::None => { 0 } }",
    ] {
        let src = format!(
            "{PRE}fn gen<T: Copy>(x: T, o: Option<T>) -> Int {{ {body} }}\nfn main() {{}}\n"
        );
        let d = check_m2(&src).expect_err("same-block let of payload binding must fail E1009");
        assert_eq!(d.code, codes::E1009, "{body}");
        assert!(
            d.message.contains("already declared in this block"),
            "{d:?}"
        );
    }
}

#[test]
fn immutable_local_assignment_reports_e1106_let_mut_help_matching_plain() {
    // Non-bridged assignment (value mentions T) on an immutable local:
    let src = format!(
        "{PRE}fn gen<T: Copy>(t: T) -> Int {{ let v: Int = 1; v = t; v }}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("assignment to immutable local must fail E1106");
    assert_eq!(d.code, codes::E1106);
    assert_eq!(
        d.help,
        "declare the binding as `let mut v = ...;` if it must change."
    );
}

#[test]
fn immutable_parameter_assignment_uses_shared_fresh_local_suggestion() {
    // Non-bridged assignment (value mentions T) on an immutable parameter:
    let src = format!(
        "{PRE}fn gen<T: Copy>(x: T, x_mut: Bool) -> Int {{ x = x; x_mut }}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("assignment to parameter x must fail E1106");
    assert_eq!(d.code, codes::E1106);
    assert!(d.help.contains("`let mut x_mut2 = x;`"), "{d:?}");
    assert!(
        d.help.contains("assign to `x_mut2` instead of `x`"),
        "{d:?}"
    );
}
