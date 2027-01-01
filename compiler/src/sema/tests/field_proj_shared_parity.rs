//! Parity tests for the shared field-projection shape rule
//! (`check_field_projection_shape` in `checker/exprs.rs`) used by both
//! `Checker::check_field` and template precheck (`check_field_bound`).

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

fn assert_field_proj_parity(body: &str) {
    let prelude_plain = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nfn id_g(u: Int) -> Int { u }\n";
    let prelude_gen = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nfn id_g<U: Copy>(u: U) -> U { u }\n";
    let psrc = format!(
        "{prelude_plain}fn probe(n: Int, t: Int) -> Int {{\n{body}\n    n\n}}\nfn main() {{}}\n"
    );
    let gsrc = format!(
        "{prelude_gen}fn probe<T: Copy>(n: Int, t: T) -> Int {{\n{body}\n    t\n}}\nfn main() {{}}\n"
    );
    let dp = check_m2(&psrc).expect_err("plain field probe must fail");
    let dg = check_m2(&gsrc).expect_err("template field probe must fail");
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
fn field_projection_unknown_field_and_non_record_base_match_plain_checker() {
    for body in [
        "    let p = Point(x: 1, y: 2); let z = p.missing; print(z);",
        "    let z = n.x; print(z);",
        "    let z = true.x; print(z);",
        "    let z = (id_g(n)).x; print(z);",
        "    let z = (id_g(n)).x.y; print(z);",
        "    let z = id_g(n).missing_x; print(z);",
        "    let c = Color::Red; let z = c.x; print(z);",
        "    if n.x > 0 { print(1); }",
    ] {
        assert_field_proj_parity(body);
    }
}

#[test]
fn field_projection_on_symbolic_t_keeps_copy_bound_rule() {
    let src = "record Point { x: Int }\nfn f<T: Copy>(t: T) -> Int {\n    let z = t.x;\n    z\n}\nfn main() {}\n";
    let d = check_m2(src).expect_err("field on T must fail");
    assert_eq!(d.code, codes::E1137, "{d:?}");
}
