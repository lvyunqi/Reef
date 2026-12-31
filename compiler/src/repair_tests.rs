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
        "fn main() { loop { print(1); break; } }",
        "fn f(x: Int) -> Int { return x; } fn main() { print(f(9)); }",
        r#"fn main() { print("a // not a comment 中"); }"#,
        "fn zero() {} fn main() { zero(); }",
    ];
    let m2_corpus = [
        "fn main() { let x = if true { 1 } else { 2 }; print(x); }",
        "fn main() { let x = { let y = 3; y + 1 }; print(x); }",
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

fn unary_position_bodies() -> Vec<String> {
    let bodies = [
        "let x = -true;",
        "let x = -true + 1; print(x);",
        "let b = !1; print(b);",
        "let b = !0; print(b);",
        "let x = !(-true); print(x);",
        "let x = -(1 < 2); print(x);",
        "let x = (-(false)); print(x);",
        "let mut x = 0; x = -true; print(x);",
        "let mut b = false; b = !1; print(b);",
        "let b: Bool = -true; print(b);",
        "let b: Bool = !1; print(b);",
        "let i: Int = !true; print(i);",
        "if -true { print(1); }",
        "if !1 { print(1); }",
        "while !1 { break; }",
        "if true { if !1 { print(1); } }",
        "let x = 1 + -true; print(x);",
        "let x = !true + 1; print(x);",
        "let b = -true == false; print(b);",
        "let b = !1 == true; print(b);",
        "let b = -true && false; print(b);",
        "discard -true;",
        "-true;",
        "!1;",
        "print(-true);",
        "print(!1);",
        "let b = -true;",
        "let b = if true { !1 } else { false }; print(b);",
        "let b = if true { -true } else { false };",
        "let x = { let y = !1; y }; print(x);",
        "let x = { !1 }; print(x);",
        "discard (!1);",
        "discard -(false);",
        "return -true;",
        "return !1;",
        "return;",
        "fn_call_arg();",
    ];
    let mut out: Vec<String> = bodies
        .iter()
        .map(|b| format!("fn f() {{ {b} }} fn main() {{}}"))
        .collect();
    // Full-program shapes with non-unit return types, function parameters, calls, records, conditions and blocks.
    let full = [
        r#"fn f(b: Bool) -> Int { return -b; } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Int { -b } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Bool { -b } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Bool { return -b; } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Bool { if -b { true } else { false } } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Bool { let r: Bool = if b { -b } else { false }; r } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Bool { let r: Bool = if b { !1 } else { false }; r } fn main() { print(f(true)); }"#,
        r#"fn f(x: Int) -> Bool { x == !1 } fn main() { print(f(1)); }"#,
        r#"fn f(x: Bool) -> Int { x + !0 } fn main() { print(f(true)); }"#,
        r#"fn f(x: Int) -> Bool { if x < -true { true } else { false } } fn main() { print(f(1)); }"#,
        r#"fn f(b: Bool) -> Int { if -b { 1 } else { 0 } } fn main() { print(f(true)); }"#,
        r#"fn f(b: Bool) -> Int { if !1 { 1 } else { 0 } } fn main() { print(f(true)); }"#,
        r#"fn zero() {} fn f() -> Int { -zero() } fn main() { print(f()); }"#,
        r#"fn zero() {} fn f() { let x = -zero(); print(x); } fn main() { f(); }"#,
        r#"fn zero() {} fn f() { if -zero() { print(1); } } fn main() { f(); }"#,
        r#"fn u(x: Int) -> Int { x } fn f() { let a = u(!true); print(a); } fn main() { f(); }"#,
        r#"fn u(x: Bool) -> Bool { x } fn f() { let a = u(-true); print(a); } fn main() { f(); }"#,
        r#"fn u(x: Int) -> Int { x } fn f() -> Int { u(!false) } fn main() { print(f()); }"#,
        r#"fn u(x: Bool) -> Bool { x } fn f() -> Bool { u(!1) } fn main() { print(f()); }"#,
        r#"fn f() -> Bool { let mut ok = true; ok = -false; ok } fn main() { print(f()); }"#,
        r#"fn f() -> Int { let mut n = 1; n = -true; n } fn main() { print(f()); }"#,
        r#"record Point { x: Int, y: Int } fn main() { let p = Point(x: -true, y: 1); print(p.x); }"#,
        r#"record Box { b: Bool } fn main() { let p = Box(b: !1); print(p.b); }"#,
        r#"fn f(b: Bool) { let r = if b { -true } else { -false }; print(r); } fn main() { f(true); }"#,
        r#"fn f() { loop { if !0 { break; } } } fn main() { f(); }"#,
        r#"fn f() { { let x = -true; print(x); } } fn main() { f(); }"#,
        r#"fn f() { { !1 } } fn main() { f(); }"#,
        r#"fn f() { // 中文注释
    let x = -(true); print(x); } fn main() { f(); }"#,
    ];
    out.extend(full.iter().map(|s| (*s).to_string()));
    out
}

#[test]
fn unary_repairs_recheck_or_stay_prose_only_across_positions() {
    // REQ-901/902: every non-EOF unary repair action must be complete on its
    // own (applying the emitted actions once makes the whole program pass
    // `check_source`), or the diagnostic stays prose-only with no partial
    // Replace attached.
    let mut checked_repairs = 0usize;
    let mut checked_prose_only = 0usize;
    for source in unary_position_bodies() {
        for edition in [Edition::M1, Edition::M2] {
            let Err(diagnostic) = check_source(&source, edition) else {
                continue;
            };
            let bare = Diagnostic::new(
                diagnostic.code,
                diagnostic.location,
                diagnostic.message.clone(),
                diagnostic.reason.clone(),
                diagnostic.help.clone(),
            );
            assert_eq!(
                diagnostic.render_text("unary.rf"),
                bare.render_text("unary.rf")
            );
            assert_eq!(
                diagnostic.render_json("unary.rf"),
                bare.render_json("unary.rf")
            );
            if diagnostic.repairs().is_empty() {
                checked_prose_only += 1;
                continue;
            }
            for action in diagnostic.repairs() {
                assert_eq!(action.applicability(), Applicability::RequiresReview);
                let RepairAction::Replace { start, end, .. } = action else {
                    panic!("unexpected non-Replace repair on unary diagnostic: {action:?}");
                };
                assert!(start <= end && *end <= source.len());
                assert!(source.is_char_boundary(*start) && source.is_char_boundary(*end));
            }
            let repaired = apply_actions(&source, diagnostic.repairs());
            assert_ne!(repaired, source, "repair changed nothing for {source:?}");
            check_source(&repaired, edition).unwrap_or_else(|after| {
                panic!(
                    "unary repair failed recheck:\n  source: {source:?}\n  repaired: {repaired:?}\n  edition: {edition:?}\n  help: {}\n  after: {} {} ({after:?})",
                    diagnostic.help, after.code, after.message
                )
            });
            checked_repairs += 1;
        }
    }
    assert!(
        checked_repairs > 40,
        "expected broad unary repair coverage, got {checked_repairs}"
    );
    assert!(
        checked_prose_only > 40,
        "expected prose-only unary cases, got {checked_prose_only}"
    );
}

#[test]
fn uncalled_templates_share_unary_repair_actions_with_plain_functions() {
    // P1/P2: an uncalled template must build its concrete unary operand help
    // from the same position `Context` as the ordinary checker, so a position
    // that rejects `-`'s `Int` result (or `!`'s `Bool` result) never receives a
    // partial operand replacement that would still fail in that position.
    let bodies = [
        ("", "let x = -true; print(x);"),
        ("", "let b: Bool = -true; print(b);"),
        ("", "let b: Bool = !1; print(b);"),
        ("", "let i: Int = !true; print(i);"),
        ("", "let x = -true + 1; print(x);"),
        ("", "let b = !true + 1; print(b);"),
        ("", "if -true { print(1); }"),
        ("", "if !1 { print(1); }"),
        ("", "while !1 { break; }"),
        ("", "discard -true;"),
        ("", "!1;"),
        ("", "print(-true);"),
        ("", "let mut b = true; b = -false; print(b);"),
        ("", "let mut n = 0; n = !true; print(n);"),
        ("", "let b = if true { !1 } else { false }; print(b);"),
        ("", "let b = if true { -true } else { false };"),
    ];
    for (prelude, body) in bodies {
        let plain = format!("{prelude}fn f() {{ {body} }} fn main() {{}}");
        let tmpl = format!("{prelude}fn f<T: Copy>(t: T) {{ {body} }} fn main() {{}}");
        let pd = check_source(&plain, Edition::M2).expect_err("plain must be rejected");
        let td = check_source(&tmpl, Edition::M2).expect_err("template must be rejected");
        assert_eq!(
            pd.code, td.code,
            "code mismatch for {body}: {pd:?} vs {td:?}"
        );
        assert_eq!(
            pd.help, td.help,
            "help mismatch for {body}: {} vs {}",
            pd.help, td.help
        );
        assert_eq!(
            repair_payloads(&plain, pd.repairs()),
            repair_payloads(&tmpl, td.repairs()),
            "repair mismatch for {body}: {:?} vs {:?}",
            pd.repairs(),
            td.repairs()
        );
        if !td.repairs().is_empty() {
            let repaired = apply_actions(&tmpl, td.repairs());
            check_source(&repaired, Edition::M2).unwrap_or_else(|after| {
                panic!(
                    "template repair failed recheck:\n  tmpl: {tmpl}\n  repaired: {repaired}\n  help: {}\n  after: {} {}",
                    td.help, after.code, after.message
                )
            });
        }
    }

    // Return/tail contexts and branch tails inside templates.
    let typed = [
        (
            "fn f() -> Bool { -true }",
            "fn f<T: Copy>(t: T) -> Bool { -true }",
        ),
        (
            "fn f() -> Bool { return -true; }",
            "fn f<T: Copy>(t: T) -> Bool { return -true; }",
        ),
        (
            "fn f() -> Bool { !1 }",
            "fn f<T: Copy>(t: T) -> Bool { !1 }",
        ),
        (
            "fn f(x: Bool) -> Bool { if x { -true } else { false } }",
            "fn f<T: Copy>(t: T, x: Bool) -> Bool { if x { -true } else { false } }",
        ),
        (
            "fn f(x: Bool) -> Bool { if x { !1 } else { false } }",
            "fn f<T: Copy>(t: T, x: Bool) -> Bool { if x { !1 } else { false } }",
        ),
    ];
    for (plain, tmpl) in typed {
        let ps = format!("{plain} fn main() {{}}");
        let ts = format!("{tmpl} fn main() {{}}");
        let pd = check_source(&ps, Edition::M2).expect_err("plain typed fn rejected");
        let td = check_source(&ts, Edition::M2).expect_err("template typed fn rejected");
        assert_eq!(pd.code, td.code, "typed code mismatch for {plain}");
        assert_eq!(pd.help, td.help, "typed help mismatch for {plain}");
        assert_eq!(
            repair_payloads(&ps, pd.repairs()),
            repair_payloads(&ts, td.repairs()),
            "typed repair mismatch for {plain}"
        );
        if !td.repairs().is_empty() {
            let repaired = apply_actions(&ts, td.repairs());
            check_source(&repaired, Edition::M2).expect("repaired template must recheck cleanly");
        }
    }
}

/// Normalizes `Replace` actions to `(replaced_slice, replacement_text)` so
/// two programs sharing a suffix can be compared independent of their
/// leading offset differences.
fn repair_payloads(source: &str, actions: &[RepairAction]) -> Vec<(String, String)> {
    actions
        .iter()
        .map(|a| match a {
            RepairAction::Replace { start, end, text } => {
                (source[*start..*end].to_string(), text.clone())
            }
            RepairAction::Append { text } => (String::new(), text.clone()),
        })
        .collect()
}
