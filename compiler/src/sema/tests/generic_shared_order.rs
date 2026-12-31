//! Differential tests for shared-rule precedence in template definition
//! precheck versus the ordinary `Checker`: assignment target resolution and
//! mutability before right-hand-side checks, record constructor name and
//! per-field shape order before field values, closing-parenthesis location
//! for `missing_fields`, and case payload shape before payload values.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repair_texts(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                let _ = (&source[*start..*end], text);
                format!("replace:{text}")
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn assert_parity(prelude: &str, plain_sig: &str, gen_sig: &str, body: &str) {
    let plain_src =
        format!("{prelude}\nfn probe({plain_sig}) -> Int {{\n    {body}\n}}\nfn main() {{}}\n");
    let gen_src = format!(
        "{prelude}\nfn probe<T: Copy>({gen_sig}) -> T {{\n    {body}\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&plain_src).expect_err("plain probe must fail");
    let dg = check_m2(&gen_src).expect_err("template probe must fail at definition");
    assert_eq!(
        dg.code, dp.code,
        "code mismatch for `{body}`:\nplain={dp:?}\ngen={dg:?}"
    );
    assert_eq!(dg.message, dp.message, "message for `{body}`");
    assert_eq!(dg.reason, dp.reason, "reason for `{body}`");
    assert_eq!(dg.help, dp.help, "help for `{body}`");
    assert_eq!(dg.location, dp.location, "location for `{body}`");
    assert_eq!(
        repair_texts(&plain_src, &dp),
        repair_texts(&gen_src, &dg),
        "repairs for `{body}`"
    );
}

const PRELUDE: &str = "record Point { x: Int, y: Int }\nrecord Wrap { inner: Point, ok: Bool }\nvariant Shape { Circle(Int), Empty }\nfn take_int(v: Int) -> Int { v }\nfn id_g<U: Copy>(v: U) -> U { v }\n";

#[test]
fn assignment_target_and_mutability_precede_rhs_like_plain_checker() {
    let cases: Vec<&str> = vec![
        "n = t;",
        "n = t + missing;",
        "n = t + 1; let n_mut = 2;",
        "n = t + 1; let n_mut = 2; let n_mut2 = 3;",
        "Point = t;",
        "Shape = t;",
        "take_int = t;",
        "id_g = t;",
        "unknown_target = id_g(1);",
        "missing_local = t + 1;",
    ];
    for body in cases {
        assert_parity(PRELUDE, "n: Int", "n: Int, t: T", &format!("{body} 1"));
    }

    for body in ["m = t + missing; 1", "m = missing + t; 1"] {
        let plain_src = format!(
            "{PRELUDE}\nfn probe(t: Int) -> Int {{ let mut m: Int = 0; {body} }}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{ let mut m: Int = 0; {body} }}\nfn main() {{}}\n"
        );
        let dp = check_m2(&plain_src).expect_err("plain must fail");
        let dg = check_m2(&gen_src).expect_err("gen must fail");
        assert_eq!(dg.code, dp.code, "{body}: {dp:?} vs {dg:?}");
        assert_eq!(dg.message, dp.message, "{body}");
        assert_eq!(dg.help, dp.help, "{body}");
    }
}

#[test]
fn immutable_parameter_fresh_local_suggestion_matches_plain_checker() {
    let plain_src = format!(
        "{PRELUDE}\nfn probe(n: Int) -> Int {{ n = 1; let n_mut = 1; let n_mut2 = 2; n }}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(n: Int, t: T) -> T {{ n = t; let n_mut = 1; let n_mut2 = 2; t }}\nfn main() {{}}\n"
    );
    let dp = check_m2(&plain_src).expect_err("plain must fail");
    let dg = check_m2(&gen_src).expect_err("template must fail");
    assert_eq!(dp.code, codes::E1106);
    assert_eq!(dg.code, codes::E1106);
    assert_eq!(dg.help, dp.help);
    assert!(dg.help.contains("n_mut3"), "expected n_mut3 in {}", dg.help);
}

#[test]
fn record_construct_precedence_and_location_match_plain_checker() {
    for body in [
        "let p = Point(x: t, bogus: missing); t",
        "let p = Point(x: t, x: 2); t",
        "let p = Point(y: t, x: 1); t",
        "let p = Point(x: true, bogus: missing, y: t); t",
        "let p = Point(x: t, bogus: missing, y: 1); t",
        "let p = Point(y: true, x: t); t",
        "let p = Point(x: id_g(1)); t",
        "let p = Point(x: 1, y: id_g(1)); t",
        "let p = Point(); t",
        "let p = take_int(v: t); t",
        "let p = id_g(x: t); t",
        "let p = NoSuchRec(x: t); t",
    ] {
        let plain_src =
            format!("{PRELUDE}\nfn probe(t: Int) -> Int {{ {body} }}\nfn main() {{}}\n");
        let gen_src =
            format!("{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{ {body} }}\nfn main() {{}}\n");
        let dp = check_m2(&plain_src).expect_err("plain must fail");
        let dg = check_m2(&gen_src).expect_err("template must fail");
        assert_eq!(
            dg.code, dp.code,
            "code for `{body}`: plain={dp:?} gen={dg:?}"
        );
        assert_eq!(dg.message, dp.message, "message for `{body}`");
        assert_eq!(dg.location, dp.location, "location for `{body}`");
        if dp.code != codes::E1120 {
            assert_eq!(dg.help, dp.help, "help for `{body}`");
        }
    }
}

#[test]
fn local_variable_as_named_constructor_uses_symbolic_type_help() {
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{ let p = t(x: 1); t }}\nfn main() {{}}\n"
    );
    let dg = check_m2(&gen_src).expect_err("calling T local as named constructor must fail");
    assert_eq!(dg.code, codes::E1007, "{dg:?}");
    assert!(
        !dg.help.contains("Int"),
        "T-typed local callee help must not fake Int: {}",
        dg.help
    );
}

#[test]
fn positional_record_call_location_matches_plain_checker() {
    for body in [
        "let x = Point(); t",
        "let x = Point(1); t",
        "let x = Point(1, 2, 3); t",
    ] {
        assert_parity(PRELUDE, "n: Int", "n: Int, t: T", body);
    }
}

#[test]
fn case_payload_shape_precedes_payload_value_errors() {
    for body in [
        "let s = Shape::Empty(t); t",
        "let s = Shape::Empty(t + missing); t",
        "let s = Shape::Empty(); t",
        "let s = Shape::Circle(); t",
        "let s = Shape::Nope(t); t",
        "let s = MissingVar::Nope(t); t",
    ] {
        let plain_src =
            format!("{PRELUDE}\nfn probe(t: Int) -> Int {{ {body} }}\nfn main() {{}}\n");
        let gen_src =
            format!("{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{ {body} }}\nfn main() {{}}\n");
        let dp = check_m2(&plain_src).expect_err("plain must fail");
        let dg = check_m2(&gen_src).expect_err("template must fail");
        assert_eq!(dg.code, dp.code, "{body}: plain={dp:?} gen={dg:?}");
        assert_eq!(dg.message, dp.message, "{body}");
        assert_eq!(dg.help, dp.help, "{body}");
        assert_eq!(dg.location, dp.location, "{body}");
    }
}

#[test]
fn named_function_on_type_param_function_does_not_fake_int_sample() {
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{ let p = id_g(x: t); t }}\nfn main() {{}}\n"
    );
    let dg = check_m2(&gen_src).expect_err("named constructor on template must fail");
    assert_eq!(dg.code, codes::E1120, "{dg:?}");
    assert!(
        !dg.help.contains("id_g(0)"),
        "sample call for `U` parameter must not fake Int `0`: {}",
        dg.help
    );
}
