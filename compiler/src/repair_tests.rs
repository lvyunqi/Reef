//! Crate-internal verification of structured repair actions (`design/0003`).

use crate::diag::{Applicability, Diagnostic, RepairAction};
use crate::edition::Edition;

fn check_source(source: &str, edition: Edition) -> Result<(), Diagnostic> {
    let tokens = crate::lexer::lex_with_edition(source, edition)?;
    let program = crate::parser::parse_with_edition(&tokens, edition)?;
    crate::sema::check_with_edition(&program, edition).map(|_| ())
}

fn apply_actions(source: &str, actions: &[RepairAction]) -> String {
    let mut text = source.to_string();
    for action in actions {
        text = action.apply(&text);
    }
    text
}

#[test]
fn recorded_repairs_recheck_cleanly_in_both_editions() {
    let samples = [
        // End-of-file completions.
        ("fn main() { let v: Int = 1", Edition::M1),
        ("fn main() { let v: Int = 1", Edition::M2),
        ("fn zero() {} fn main() { zero(", Edition::M1),
        ("fn zero() {} fn main() { zero(", Edition::M2),
        ("fn main() { print(", Edition::M1),
        ("fn main() { print", Edition::M1),
        ("fn main", Edition::M1),
        ("fn main(", Edition::M1),
        ("fn f() {} fn main() { let v: Int = 1", Edition::M1),
        (
            "fn zero() {} fn main() { zero( // trailing comment",
            Edition::M1,
        ),
        // Compound Replace + Append on typed EOF let initializer (CRLF and LF).
        ("fn main() { let x: Bool = 1", Edition::M1),
        ("fn main() { let x: Int = true", Edition::M1),
        ("fn main() {\r\n    let x: Bool = 1", Edition::M1),
        ("fn main() { let x: Bool = 1", Edition::M2),
        ("fn main() {\r\n    let x: Bool = 1", Edition::M2),
    ];

    for (source, edition) in samples {
        let diagnostic =
            check_source(source, edition).expect_err("sample must be rejected before repair");
        assert!(
            !diagnostic.repairs().is_empty(),
            "sample must carry structured repairs: {source:?} ({edition:?}) -> {diagnostic:?}"
        );
        // REQ-903: repair actions stay out of text and JSON rendering.
        let bare = Diagnostic::new(
            diagnostic.code,
            diagnostic.location,
            diagnostic.message.clone(),
            diagnostic.reason.clone(),
            diagnostic.help.clone(),
        );
        assert_eq!(
            diagnostic.render_text("sample.rf"),
            bare.render_text("sample.rf")
        );
        assert_eq!(
            diagnostic.render_json("sample.rf"),
            bare.render_json("sample.rf")
        );

        for action in diagnostic.repairs() {
            match action {
                RepairAction::Append { .. } => {
                    assert_eq!(action.applicability(), Applicability::MachineApplicable);
                }
                RepairAction::Replace { start, end, .. } => {
                    assert_eq!(action.applicability(), Applicability::RequiresReview);
                    assert!(start <= end && *end <= source.len());
                    assert!(source.is_char_boundary(*start));
                    assert!(source.is_char_boundary(*end));
                }
            }
        }

        let repaired = apply_actions(source, diagnostic.repairs());
        assert_ne!(repaired, source, "repair changed nothing for {source:?}");
        check_source(&repaired, edition).unwrap_or_else(|after| {
            panic!(
                "applying emitted actions failed recheck: {source:?} ({edition:?}) -> {repaired:?}: {} {}",
                after.code, after.message
            )
        });
    }
}

#[test]
fn unary_operand_repairs_recheck_cleanly_across_positions() {
    let sources = [
        "fn main() { let x = -true; }",
        "fn main() { let x = !1; }",
        "fn main() { let x = -(1 < 2); }",
        "fn main() { let x = !(-1); }",
        "fn main() { let x = -false; }",
        "fn f() -> Int { -true } fn main() { print(f()); }",
        "fn main() { let ok = !2; print(ok); }",
    ];
    for source in sources {
        let d = check_source(source, Edition::M1).expect_err("unary type mismatch rejected");
        assert!(
            !d.repairs().is_empty(),
            "{source}: expected repair in {d:?}"
        );
        let repaired = apply_actions(source, d.repairs());
        check_source(&repaired, Edition::M1)
            .unwrap_or_else(|e| panic!("{source} repaired to {repaired} failed: {e:?}"));
    }
}

#[test]
fn incomplete_completions_never_emit_partial_repair_actions() {
    for (source, edition) in [
        ("fn zero() {} fn other() { let v: Int = 1", Edition::M1),
        ("fn zero() {} fn other() { let v: Int = 1", Edition::M2),
        ("fn f(x: Int", Edition::M1),
        ("fn zero() {} fn f() -> Int { zero(", Edition::M1),
    ] {
        let d = check_source(source, edition).expect_err("source must be rejected");
        assert!(
            d.repairs().is_empty(),
            "partial completion must stay prose-only: {source:?} -> {:?}",
            d.repairs()
        );
    }
}
