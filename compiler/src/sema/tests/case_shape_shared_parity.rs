//! Differential parity tests for `E1017` case-constructor payload presence
//! between `Checker` and generic template definition precheck (`E1017` rule
//! shared in `case_match::check_case_payload_presence`).

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    match super::check::check_with_edition(&program, Edition::M2) {
        Ok(_) => Ok(()),
        Err(d) => Err(d),
    }
}

const PRE: &str = concat!(
    "variant Color { Red, Green(Int), Blue(Bool) }\n",
    "record Point { x: Int, y: Int }\n",
    "variant ParseError { Bad, Worse }\n",
);

#[test]
fn user_variant_payload_presence_matches_checker_across_positions() {
    // Surplus payload on Color::Red, surplus parentheses on Color::Red(), missing payload on Color::Green.
    let cases = [
        ("let v = Color::Red(1); discard v; 0", " -> Int"),
        ("return Color::Red(1);", " -> Color"),
        ("let v: Color = Color::Red(); v", " -> Color"),
        ("let v = Color::Green; discard v; 0", " -> Int"),
        ("if true { Color::Red(1) } else { Color::Red }", " -> Color"),
        ("let v: Int = Color::Green; v", " -> Int"),
        ("{ Color::Green }", ""),
    ];
    for (body, rt) in cases {
        let p_body = body.to_string();
        // Non-T generic body (no t) -> should be byte-identical after name alignment.
        // Use direct exact comparison on the same body text since signatures padded to same length:
        let plain_src =
            format!("{PRE}fn f         (p: Int){rt} {{\n{p_body}\n}}\nfn main() {{}}\n");
        let gen_src = format!("{PRE}fn f<T: Copy>(p: Int){rt} {{\n{p_body}\n}}\nfn main() {{}}\n");
        let p = check_m2(&plain_src).expect_err("plain must fail E1017");
        let g = check_m2(&gen_src).expect_err("template must fail E1017");
        assert_eq!(p.code, codes::E1017);
        assert_eq!(g.code, codes::E1017);
        assert_eq!(p.location.line, g.location.line, "body={body}");
        assert_eq!(p.location.column, g.location.column, "body={body}");
        assert_eq!(p.message, g.message);
        assert_eq!(p.help, g.help);
    }
    // Also test tail position Color return
    let plain_tail =
        format!("{PRE}fn f         (p: Int) -> Color {{ Color::Green }}\nfn main() {{}}\n");
    let gen_tail =
        format!("{PRE}fn f<T: Copy>(p: Int) -> Color {{ Color::Green }}\nfn main() {{}}\n");
    let p = check_m2(&plain_tail).expect_err("plain tail must fail");
    let g = check_m2(&gen_tail).expect_err("gen tail must fail");
    assert_eq!(
        (p.code, p.location.line, p.location.column, &p.message),
        (g.code, g.location.line, g.location.column, &g.message)
    );
}

#[test]
fn unbridged_user_variant_payload_shape_wins_before_inner_errors() {
    // `t` reference prevents PlainBridge; E1017 on header must precede inner E1101/E1001 in payload.
    let src = format!(
        "{PRE}fn f<T: Copy>(t: T, p: Int) -> Color {{\n    Color::Red(t)\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&src).expect_err("surplus t on Color::Red must report E1017");
    assert_eq!(d.code, codes::E1017, "{d:?}");
    assert_eq!(d.message, "case `Color::Red` takes no payload");
    assert_eq!(d.help, "write `Color::Red` without parentheses.");
    // For a missing payload on Color::Green in return position:
    let src2 = format!(
        "{PRE}fn f<T: Copy>(t: T, p: Int) -> Color {{\n    Color::Green\n}}\nfn main() {{}}\n"
    );
    let d2 = check_m2(&src2).expect_err("missing payload must report E1017");
    assert_eq!(d2.code, codes::E1017);
    assert_eq!(d2.message, "case `Color::Green` requires a payload value");
    assert_eq!(
        d2.help,
        "pass one value of type `Int` in parentheses, such as `Color::Green(0)`."
    );
}

#[test]
fn result_payload_presence_runs_after_e1135_and_matches_checker() {
    // Result context present -> E1017 for Result::Ok() / Result::Err (since Ok/Err take 1 payload).
    // In Checker, Result::Ok() with declared Result return: check_result_case -> check_case_payload_shape
    // case.payload = Some(Int), value = None -> missing payload E1017 at open_loc or location!
    // Result::Ok takes 1 arg so `Result::Ok` (bare) in `Result` tail is missing payload E1017 (not valid).
    let plain_src = format!(
        "{PRE}fn f         (p: Int) -> Result<Int, ParseError> {{ Result::Ok }}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{PRE}fn f<T: Copy>(p: Int) -> Result<Int, ParseError> {{ Result::Ok }}\nfn main() {{}}\n"
    );
    // Note: Result<Int, ParseError> return does not mention T, allowed in template signature.
    let p = check_m2(&plain_src).expect_err("plain Result::Ok missing payload must fail");
    let g = check_m2(&gen_src).expect_err("template Result::Ok missing payload must fail");
    assert_eq!(p.code, codes::E1017, "plain: {p:?}");
    assert_eq!(g.code, codes::E1017, "gen: {g:?}");
    assert_eq!(
        (p.location.line, p.location.column, &p.message, &p.help),
        (g.location.line, g.location.column, &g.message, &g.help)
    );
    // Without Result enclosing context -> E1135 wins over E1017 on both paths.
    let p2 = check_m2(&format!(
        "{PRE}fn f         (p: Int) -> Int {{ Result::Ok(1) }}\nfn main() {{}}\n"
    ))
    .expect_err("plain E1135");
    let g2 = check_m2(&format!(
        "{PRE}fn f<T: Copy>(p: Int) -> Int {{ Result::Ok(1) }}\nfn main() {{}}\n"
    ))
    .expect_err("gen E1135");
    assert_eq!(p2.code, codes::E1135);
    assert_eq!(g2.code, codes::E1135);
    assert_eq!(
        (p2.location.line, p2.location.column),
        (g2.location.line, g2.location.column)
    );
}
