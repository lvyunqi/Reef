//! Differential tests for shared-rule precedence in template definition
//! precheck versus the ordinary `Checker`: assignment target resolution and
//! mutability before right-hand-side checks, record constructor name and
//! per-field shape order before field values, closing-parenthesis location
//! for `missing_fields`, and case payload shape before payload values.
//!
//! Probe bodies put each statement on its own line indented by 4 spaces and
//! place the symbolic `t` only on the final tail line (or in non-`T` positions)
//! so line/column and help texts match the plain function probe verbatim.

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

#[derive(Clone, Copy)]
struct ProbeSig {
    plain_params: &'static str,
    plain_ret: &'static str,
    plain_tail: &'static str,
    gen_params: &'static str,
    gen_ret: &'static str,
    gen_tail: &'static str,
}

fn collect_parity_diff(prelude: &str, sig: ProbeSig, stmts: &str) -> Option<String> {
    let plain_src = format!(
        "{prelude}\nfn probe({}) -> {} {{\n{stmts}\n    {}\n}}\nfn main() {{}}\n",
        sig.plain_params, sig.plain_ret, sig.plain_tail
    );
    let gen_src = format!(
        "{prelude}\nfn probe<T: Copy>({}) -> {} {{\n{stmts}\n    {}\n}}\nfn main() {{}}\n",
        sig.gen_params, sig.gen_ret, sig.gen_tail
    );
    match (check_m2(&plain_src), check_m2(&gen_src)) {
        (Err(dp), Err(dg)) => {
            let mut diffs = Vec::new();
            if dp.code != dg.code {
                diffs.push(format!("code plain={} gen={}", dp.code, dg.code));
            }
            if dp.message != dg.message {
                diffs.push(format!(
                    "message\n    plain: {}\n    gen:   {}",
                    dp.message, dg.message
                ));
            }
            if dp.reason != dg.reason {
                diffs.push(format!(
                    "reason\n    plain: {}\n    gen:   {}",
                    dp.reason, dg.reason
                ));
            }
            if dp.help != dg.help {
                diffs.push(format!(
                    "help\n    plain: {}\n    gen:   {}",
                    dp.help, dg.help
                ));
            }
            if dp.location != dg.location {
                diffs.push(format!(
                    "location plain={:?} gen={:?}",
                    dp.location, dg.location
                ));
            }
            let rplain = repair_texts(&plain_src, &dp);
            let rgen = repair_texts(&gen_src, &dg);
            if rplain != rgen {
                diffs.push(format!("repairs plain={rplain:?} gen={rgen:?}"));
            }
            if diffs.is_empty() {
                None
            } else {
                Some(format!("stmts:\n{stmts}\ndiffs:\n  {}", diffs.join("\n  ")))
            }
        }
        (Ok(()), Ok(())) => Some(format!("both accepted stmts:\n{stmts}")),
        (Ok(()), Err(dg)) => Some(format!(
            "plain accepted, template rejected:\n{stmts}\n{dg:?}"
        )),
        (Err(dp), Ok(())) => Some(format!(
            "template accepted, plain rejected:\n{stmts}\n{dp:?}"
        )),
    }
}

const PRELUDE: &str = "record Point { x: Int, y: Int }\nrecord Wrap { inner: Point, ok: Bool }\nvariant Shape { Circle(Int), Empty }\nfn u() {}\nfn take_int(v: Int) -> Int { v }\nfn id_g<U: Copy>(v: U) -> U { v }\n";

const RET_T: ProbeSig = ProbeSig {
    plain_params: "n: Int",
    plain_ret: "Int",
    plain_tail: "1",
    gen_params: "n: Int, t: T",
    gen_ret: "T",
    gen_tail: "t",
};

const RET_INT_WITH_T: ProbeSig = ProbeSig {
    plain_params: "n: Int, t: Int",
    plain_ret: "Int",
    plain_tail: "n + t",
    gen_params: "n: Int, t: T",
    gen_ret: "Int",
    gen_tail: "n",
};

fn assert_cases(sig: ProbeSig, stmts_list: &[&str]) {
    let mut failures = Vec::new();
    for stmts in stmts_list {
        let body = format!("    {}", stmts.replace('\n', "\n    "));
        if let Some(d) = collect_parity_diff(PRELUDE, sig, &body) {
            failures.push(d);
        }
    }
    assert!(
        failures.is_empty(),
        "{} parity failures:\n\n{}",
        failures.len(),
        failures.join("\n=====\n")
    );
}

#[test]
fn assignment_target_and_mutability_precede_rhs_like_plain_checker() {
    assert_cases(
        RET_T,
        &[
            // Immutable parameter `n: Int`: `E1106` must beat RHS `t` (`E1137`)
            // and RHS `t + missing` (`E1001`), just like plain `n` vs `t: Int`.
            "n = t;",
            "n = t + missing;",
            "n = t + 1;\nlet n_mut = 2;",
            "n = t + 1;\nlet n_mut = 2;\nlet n_mut2 = 3;",
            // Non-variable assignment targets (existence/kind before RHS).
            "Point = t;",
            "Shape = t;",
            "take_int = t;",
            // Unknown target with non-bridged RHS (`id_g(1)` template call).
            "unknown_target = id_g(1);",
        ],
    );
    assert_cases(
        RET_INT_WITH_T,
        &[
            // Mutable local target: RHS is checked and its concrete errors
            // (and undefined-name context) must match plain.
            "let mut m: Int = 0;\nm = t + missing;",
            "let mut m: Int = 0;\nm = missing + t;",
            "missing_local = t + 1;",
            "missing_local = missing_rhs;",
        ],
    );
}

#[test]
fn immutable_parameter_fresh_local_suggestion_matches_plain_checker() {
    let plain_src = format!(
        "{PRELUDE}\nfn probe(n: Int) -> Int {{\n    n = 1;\n    let n_mut = 1;\n    let n_mut2 = 2;\n    n\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(n: Int, t: T) -> T {{\n    n = t;\n    let n_mut = 1;\n    let n_mut2 = 2;\n    t\n}}\nfn main() {{}}\n"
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
    assert_cases(
        RET_T,
        &[
            // Template call `id_g(1)` blocks whole-construct bridging while
            // producing concrete `Int` (not `T`), so field shape and value
            // precedence is exercised in the symbolic walker.
            "let p = Point(x: id_g(true), bogus: 1);",
            "let p = Point(bogus: id_g(1), x: true);",
            "let p = Point(x: id_g(1), x: 2);",
            "let p = Point(y: id_g(1), x: 1);",
            "let p = Point(y: true, x: id_g(1));",
            "let p = Point(x: id_g(1));",
            "let p = Point();",
            "let p = Point(x: id_g(1), bogus: 2);",
            "let p = Point(x: u(), y: id_g(1));",
            "let x = Point();",
            "let x = Point(1);",
            "let x = Point(1, 2, 3);",
            "let p = take_int(v: id_g(1));",
            "let p = id_g(x: 1);",
            "let p = NoSuchRec(x: id_g(1));",
            "let v = 1;\nlet p = v(x: id_g(1));",
        ],
    );
    // Symbolic `T` in a concrete field value: `E1137` bound rule still applies
    // and must not be masked by a later field's inner error? In plain `t: Int`
    // field `x` succeeds so field 2 shape (`bogus`) wins. In a template, field
    // 1 value `t` fails concrete `Int` field layout with `E1137` — preserve
    // per-field interleaving (field 1 value before field 2 shape).
    assert_cases(RET_INT_WITH_T, &["let p = Point(x: true, bogus: 1);"]);

    // Per-field interleaving also governs template-only `Copy`-bound rules
    // (RFC 0006 step 10): field 1's value `t` placed in a concrete `Int` field
    // reports `E1137` before field 2's unknown name `bogus` is even reached.
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(n: Int, t: T) -> Int {{\n    let p = Point(x: t, bogus: 1);\n    n\n}}\nfn main() {{}}\n"
    );
    let dg = check_m2(&gen_src).expect_err("T into concrete field must report E1137");
    assert_eq!(dg.code, codes::E1137, "{dg:?}");
}

#[test]
fn local_variable_as_named_constructor_uses_symbolic_type_help() {
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{\n    let p = t(x: 1);\n    t\n}}\nfn main() {{}}\n"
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
fn case_payload_shape_precedes_payload_value_errors() {
    assert_cases(
        RET_T,
        &[
            "let s = Shape::Empty(id_g(1));",
            "let s = Shape::Empty(u());",
            "let s = Shape::Empty();",
            "let s = Shape::Circle();",
            "let s = Shape::Nope(id_g(1));",
            "let s = MissingVar::Nope(id_g(1));",
            "let s = Option::Nope(id_g(1));",
            "let s = Option::None(id_g(1));",
            // Payload expression mentions `t`: shape error `E1017` on
            // `Shape::Empty` must win over checking `t` as payload value.
            "let s = Shape::Empty(t);",
            "let s = Shape::Nope(t);",
        ],
    );
}

#[test]
fn result_case_missing_payload_in_non_result_tail_matches_plain() {
    for tail in ["Result::Ok()", "Result::Ok"] {
        let prelude = format!("{PRELUDE}variant ParseError {{ InvalidDigit }}\n");
        let p2 = format!("{prelude}\nfn probe(n: Int) -> Int {{\n    {tail}\n}}\nfn main() {{}}\n");
        let g2 = format!(
            "{prelude}\nfn probe<T: Copy>(n: Int, t: T) -> Int {{\n    {tail}\n}}\nfn main() {{}}\n"
        );
        let dp = check_m2(&p2).expect_err("plain must fail");
        let dg = check_m2(&g2).expect_err("gen must fail");
        assert_eq!(dg.code, dp.code, "{tail}: {dp:?} vs {dg:?}");
        assert_eq!(dg.message, dp.message, "{tail}");
        assert_eq!(dg.help, dp.help, "{tail}");
        assert_eq!(dg.location, dp.location, "{tail}");
    }
}

#[test]
fn named_function_on_type_param_function_does_not_fake_int_sample() {
    let gen_src = format!(
        "{PRELUDE}\nfn probe<T: Copy>(t: T) -> T {{\n    let p = id_g(x: t);\n    t\n}}\nfn main() {{}}\n"
    );
    let dg = check_m2(&gen_src).expect_err("named constructor on template must fail");
    assert_eq!(dg.code, codes::E1120, "{dg:?}");
    assert!(
        !dg.help.contains("id_g(0)"),
        "sample call for `U` parameter must not fake Int `0`: {}",
        dg.help
    );
}

#[test]
fn bare_template_name_in_plain_function_matches_template_precheck() {
    for stmts in ["let x = id_g;", "id_g = 1;", "let p = id_g(x: 1);"] {
        let body = format!("    {stmts}");
        let diff = collect_parity_diff(PRELUDE, RET_T, &body);
        assert!(
            diff.is_none(),
            "template name non-call parity failed:\n{diff:?}"
        );
    }

    let shadow_plain = format!(
        "{PRELUDE}\nfn probe(n: Int) -> Int {{\n    let id_g = 5;\n    id_g\n}}\nfn main() {{}}\n"
    );
    check_m2(&shadow_plain).expect("local binding shadowing template name must pass in plain fn");
}
