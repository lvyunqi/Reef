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

fn eof_sweep_sources() -> Vec<(String, Edition)> {
    let corpus = [
        "fn main() { print(1 + 2); }",
        "fn add(a: Int, b: Int) -> Int { a + b } fn main() { print(add(3, 4)); }",
        "fn main() { let mut x = 0; while x < 10 { x = x + 1; if x == 5 { continue; } } }",
        "fn main() { let x = if true { 1 } else { 2 }; print(x); }",
        "fn main() { let x = { let y = 3; y + 1 }; print(x); }",
        "fn main() { loop { print(1); break; } }",
        "fn f(x: Int) -> Int { return x; } fn main() { print(f(9)); }",
        r#"fn main() { print("a // not a comment 中"); }"#,
        "fn zero() {} fn main() { zero(); }",
    ];
    let m2_corpus = [
        "record Point { x: Int, y: Int } fn main() { let p = Point(x: 1, y: 2); print(p.x); }",
        "variant V { A(Int), B } fn main() { let v = V::A(3); match v { V::A(n) => { print(n); }, V::B => { print(0); } } }",
        "fn f(b: Bool) -> Int { if b { return 1; } else { return 2; } } fn main() { print(f(true)); }",
        "variant E { Bad } fn g(b: Bool) -> Result<Int, E> { if b { Result::Ok(1) } else { Result::Err(E::Bad) } } fn main() { match g(true) { Result::Ok(n) => { print(n); }, Result::Err(e) => { print(0); } } }",
        "fn id<T: Copy>(x: T) -> T { x } fn main() { print(id(5)); }",
    ];

    let mut sources: Vec<(String, Edition)> = Vec::new();
    for base in corpus {
        for crlf in [false, true] {
            let text = if crlf {
                base.replace("; ", ";\r\n    ")
            } else {
                base.to_string()
            };
            sources.push((text.clone(), Edition::M1));
            sources.push((format!("{text}\n// trailing note"), Edition::M1));
            sources.push((text, Edition::M2));
        }
    }
    for base in m2_corpus {
        sources.push((base.to_string(), Edition::M2));
        sources.push((format!("{base}\n// comment at end"), Edition::M2));
    }
    sources
}

#[test]
fn eof_truncations_of_valid_programs_repair_or_stay_prose_only() {
    // REQ-901/902: every structured repair attached to an EOF completion of
    // a truncated valid program must be complete on its own (applying it
    // once yields a program that lexes, parses and checks cleanly), or the
    // diagnostic must stay prose-only with no partial actions. This sweep
    // checks every token-end prefix of representative valid programs across
    // LF, CRLF, trailing line comments and UTF-8 string literals.
    let sources = eof_sweep_sources();
    let mut checked_repairs = 0usize;
    let mut checked_prose_only = 0usize;
    for (full_source, edition) in sources {
        assert!(
            check_source(&full_source, edition).is_ok(),
            "corpus member must be valid: {full_source:?} ({edition:?})"
        );
        let lexed = crate::lexer::lex_with_edition(&full_source, edition).expect("lexes");
        let cuts: Vec<usize> = lexed
            .tokens
            .iter()
            .filter(|t| t.kind != crate::lexer::TokenKind::Eof)
            .map(|t| t.span.end)
            .collect();
        for cut in cuts {
            let prefix = &full_source[..cut];
            // Keep prefixes that end in code (plus optional trailing spaces)
            // so the input always fails at EOF rather than inside a token.
            if check_source(prefix, edition).is_ok() {
                continue;
            }
            let diagnostic = check_source(prefix, edition).expect_err("prefix rejected");
            for action in diagnostic.repairs() {
                assert_eq!(
                    action.applicability(),
                    match action {
                        RepairAction::Append { .. } => Applicability::MachineApplicable,
                        RepairAction::Replace { start, end, .. } => {
                            assert!(start <= end && *end <= prefix.len());
                            assert!(
                                prefix.is_char_boundary(*start) && prefix.is_char_boundary(*end)
                            );
                            Applicability::RequiresReview
                        }
                    }
                );
            }
            let text_render = diagnostic.render_text("trunc.rf");
            let json_render = diagnostic.render_json("trunc.rf");
            let bare = Diagnostic::new(
                diagnostic.code,
                diagnostic.location,
                diagnostic.message.clone(),
                diagnostic.reason.clone(),
                diagnostic.help.clone(),
            );
            assert_eq!(text_render, bare.render_text("trunc.rf"));
            assert_eq!(json_render, bare.render_json("trunc.rf"));

            if diagnostic.repairs().is_empty() {
                checked_prose_only += 1;
                continue;
            }
            let repaired = apply_actions(prefix, diagnostic.repairs());
            assert_ne!(
                repaired, prefix,
                "non-empty actions changed nothing: {prefix:?}"
            );
            check_source(&repaired, edition).unwrap_or_else(|after| {
                panic!(
                    "emitted repair for truncated prefix failed recheck:\n  prefix: {prefix:?}\n  repaired: {repaired:?}\n  edition: {edition:?}\n  diagnostic: {:?}\n  after: {} {} ({after:?})",
                    diagnostic.help, after.code, after.message
                )
            });
            checked_repairs += 1;
        }
    }
    assert!(
        checked_repairs > 50,
        "expected broad repair coverage, got {checked_repairs}"
    );
    assert!(
        checked_prose_only > 50,
        "expected prose-only cases, got {checked_prose_only}"
    );
}
