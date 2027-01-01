//! Parity tests for the shared record-construction field shape rule
//! (`check_construct_field_shape`) used by both the ordinary `Checker` and
//! template precheck (`generic/expr.rs::check_construct_bound`).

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
                format!("replace:{}:{text}", &source[*start..*end])
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn assert_field_shape_parity(body: &str) {
    // Plain and template probes share body text verbatim on the same line
    // numbers; no `t` appears in `body`, so line/column positions match.
    let prelude_plain = "record Point { x: Int, y: Int, z: Int }\nvariant Color { Red, Green(Int) }\nfn id_g(u: Int) -> Int { u }\n";
    let prelude_gen = "record Point { x: Int, y: Int, z: Int }\nvariant Color { Red, Green(Int) }\nfn id_g<U: Copy>(u: U) -> U { u }\n";
    let psrc = format!(
        "{prelude_plain}fn probe(n: Int, t: Int) -> Int {{\n{body}\n    n\n}}\nfn main() {{}}\n"
    );
    let gsrc = format!(
        "{prelude_gen}fn probe<T: Copy>(n: Int, t: T) -> Int {{\n{body}\n    t\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&psrc).expect_err("plain probe must fail");
    let dg = check_m2(&gsrc).expect_err("template probe must fail");
    assert_eq!(dg.code, dp.code, "body={body}: {dg:?} vs {dp:?}");
    assert_eq!(dg.location.line, dp.location.line, "line for {body}");
    assert_eq!(dg.location.column, dp.location.column, "col for {body}");
    assert_eq!(dg.message, dp.message, "message for {body}");
    assert_eq!(dg.reason, dp.reason, "reason for {body}");
    assert_eq!(dg.help, dp.help, "help for {body}");
    assert_eq!(
        repair_texts(&psrc, &dp),
        repair_texts(&gsrc, &dg),
        "repairs for {body}"
    );
}

#[test]
fn construct_field_shape_precedence_matches_plain_checker_in_bridged_and_unbridged_templates() {
    for body in [
        "    let p = Point(y: 2, x: 1, z: 3); print(p.x);",
        "    let p = Point(x: 1, x: 2, z: 3); print(p.x);",
        "    let p = Point(x: 1, z: 3, y: 2); print(p.x);",
        "    let p = Point(x: 1, y: 2, x: 3); print(p.x);",
        "    let p = Point(x: 1, y: 2, w: 3); print(p.x);",
        "    let p = Point(w: 1, x: 2); print(p.x);",
        "    let p = Point(y: true, x: 1); print(p.x);",
        "    let p = Point(x: true, y: 2, w: 3); print(p.x);",
        "    let p = Point(y: true, x: 1, z: true); print(p.x);",
        // Unbridged: id_g(n) is a generic template call returning Int, so the
        // enclosing construct/statement walks Specializer's own code.
        "    let p = Point(y: id_g(n), x: 1, z: 3); print(p.x);",
        "    let p = Point(x: id_g(n), x: 2, z: 3); print(p.x);",
        "    let p = Point(x: id_g(n), z: 3, y: 2); print(p.x);",
        "    let p = Point(x: id_g(n), w: 1); print(p.x);",
        "    let p = Point(x: id_g(n), y: true, z: 3); print(p.x);",
    ] {
        assert_field_shape_parity(body);
    }
}

#[test]
fn construct_field_shape_t_value_precedence_keeps_copy_bound_rules() {
    // `T` into a concrete `Int` field reports `E1137` after field 1's shape
    // passes; field 1's shape error (`E1116` order / `E1118` duplicate)
    // still beats field 1's `T` value.
    let prelude = "record Point { x: Int, y: Int }\n";
    let gsrc = format!(
        "{prelude}fn f<T: Copy>(t: T) -> Int {{\n    let p = Point(x: t, bogus: 1);\n    0\n}}\nfn main() {{}}\n"
    );
    let d = check_m2(&gsrc).expect_err("t in Int field must fail");
    assert_eq!(d.code, codes::E1137, "{d:?}");

    for (stmt, want) in [
        ("let p = Point(y: t, x: 1);", codes::E1116),
        ("let p = Point(x: 1, x: t);", codes::E1118),
        ("let p = Point(bogus: t);", codes::E1117),
    ] {
        let src = format!(
            "{prelude}fn f<T: Copy>(t: T) -> Int {{\n    {stmt}\n    0\n}}\nfn main() {{}}\n"
        );
        let d = check_m2(&src).expect_err("field shape error must win over t value");
        assert_eq!(d.code, want, "stmt={stmt}: {d:?}");
    }
}
