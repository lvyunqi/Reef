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

type UnarySkeleton = (&'static str, &'static str, &'static str);

fn m1_m2_unary_skeletons() -> Vec<UnarySkeleton> {
    vec![
        ("fn main() { let x = {{U}}; print(x); }", "0", "-true"),
        ("fn main() { let x = {{U}}; print(x); }", "false", "!1"),
        ("fn main() { let x = {{U}}; print(x); }", "1", "-(1 < 2)"),
        ("fn main() { let x = {{U}}; print(x); }", "1", "!(-1)"),
        (
            "fn f() -> Int { {{U}} } fn main() { print(f()); }",
            "1",
            "-true",
        ),
        (
            "fn f() -> Int { return {{U}}; } fn main() { print(f()); }",
            "1",
            "-true",
        ),
        (
            "fn f() -> Bool { {{U}} } fn main() { print(f()); }",
            "true",
            "!1",
        ),
        (
            "fn f() -> Bool { return {{U}}; } fn main() { print(f()); }",
            "true",
            "!2",
        ),
        (
            "fn f() -> Bool { let r: Bool = {{U}}; r } fn main() { print(f()); }",
            "true",
            "-true",
        ),
        (
            "fn main() { let b: Bool = {{U}}; print(b); }",
            "true",
            "-true",
        ),
        ("fn main() { let i: Int = {{U}}; print(i); }", "1", "!true"),
        ("fn main() { if {{U}} { print(1); } }", "true", "!1"),
        ("fn main() { while {{U}} { break; } }", "true", "!1"),
        ("fn main() { let x = 1 + {{U}}; print(x); }", "1", "-true"),
        ("fn main() { let x = {{U}} + 1; print(x); }", "1", "-true"),
        (
            "fn main() { let b = {{U}} == false; print(b); }",
            "true",
            "-true",
        ),
        (
            "fn main() { let b = {{U}} == true; print(b); }",
            "false",
            "!1",
        ),
        (
            "fn main() { let b = {{U}} && false; print(b); }",
            "true",
            "!1",
        ),
        (
            "fn f(x: Bool) -> Bool { x == {{U}} } fn main() { print(f(true)); }",
            "false",
            "!1",
        ),
        (
            "fn f(x: Int) -> Bool { if x < {{U}} { return true; } else { return false; } } fn main() { print(f(1)); }",
            "1",
            "-true",
        ),
    ]
}

fn call_unary_skeletons() -> Vec<UnarySkeleton> {
    vec![
        (
            "fn u(a: Int) -> Int { a } fn main() { let z = u({{U}}); print(z); }",
            "1",
            "!true",
        ),
        (
            "fn u(a: Bool) -> Bool { a } fn main() { let z = u({{U}}); print(z); }",
            "false",
            "-true",
        ),
        (
            "fn u(a: Int) -> Int { a } fn f() -> Int { u({{U}}) } fn main() { print(f()); }",
            "1",
            "!false",
        ),
        ("fn main() { print({{U}}); }", "1", "-true"),
        ("fn main() { print({{U}}); }", "false", "!1"),
        (
            "fn main() { let mut n = 0; n = {{U}}; print(n); }",
            "1",
            "-true",
        ),
        (
            "fn main() { let mut b = false; b = {{U}}; print(b); }",
            "true",
            "!1",
        ),
    ]
}

fn m2_only_unary_skeletons() -> Vec<UnarySkeleton> {
    vec![
        (
            "fn main() { let x: Int = if true { {{U}} } else { 0 }; print(x); }",
            "1",
            "-true",
        ),
        (
            "fn main() { let x: Int = if true { {{U}} } else { 0 }; print(x); }",
            "1",
            "!true",
        ),
        (
            "fn main() { let b: Bool = if true { {{U}} } else { false }; print(b); }",
            "true",
            "!1",
        ),
        (
            "fn main() { let b: Bool = if true { {{U}} } else { false }; print(b); }",
            "true",
            "-true",
        ),
        (
            "fn f(b: Bool) -> Int { if b { return {{U}}; } else { return 0; } } fn main() { print(f(true)); }",
            "1",
            "-true",
        ),
        (
            "fn f(b: Bool) -> Bool { if b { return {{U}}; } else { return false; } } fn main() { print(f(true)); }",
            "true",
            "-true",
        ),
        ("fn main() { let b = { {{U}} }; print(b); }", "false", "!1"),
        (
            "fn main() { let b = { {{U}} }; print(b); }",
            "false",
            "-true",
        ),
        ("fn main() { discard {{U}}; }", "1", "-true"),
        ("fn main() { discard {{U}}; }", "false", "!1"),
        ("fn main() { let x = ({{U}}); print(x); }", "1", "-(true)"),
        ("fn main() { let x = ({{U}}); print(x); }", "1", "-((true))"),
        (
            "fn main() { // 中文\r\n    let x = {{U}}; print(x); }",
            "1",
            "-(false)",
        ),
    ]
}

fn prose_unary_skeletons() -> Vec<(String, String, String, Edition)> {
    let mut out = Vec::new();
    let shared = [
        (
            "fn f() -> Bool { let r: Bool = {{U}}; r } fn main() { print(f()); }",
            "true",
            "-true",
        ),
        (
            "fn f() -> Int { {{U}} } fn main() { print(f()); }",
            "1",
            "!1",
        ),
        (
            "fn f() -> Bool { return {{U}}; } fn main() { print(f()); }",
            "true",
            "-true",
        ),
        (
            "fn main() { let mut b = true; b = {{U}}; print(b); }",
            "false",
            "-false",
        ),
        ("fn main() { if {{U}} { print(1); } }", "true", "-true"),
        ("fn u(a: Int) {} fn main() { u({{U}}); }", "1", "!true"),
        ("fn u(a: Bool) {} fn main() { u({{U}}); }", "true", "-true"),
        (
            "fn f(x: Bool) -> Bool { x == {{U}} } fn main() { print(f(true)); }",
            "false",
            "!1",
        ),
        ("fn main() { let i: Int = {{U}}; print(i); }", "1", "!false"),
    ];
    for (sk, good, bad) in shared {
        for edition in [Edition::M1, Edition::M2] {
            out.push((sk.to_string(), good.to_string(), bad.to_string(), edition));
        }
    }
    out.push((
        "fn f(b: Bool) -> Bool { if b { {{U}} } else { true } } fn main() { print(f(true)); }"
            .to_string(),
        "true".to_string(),
        "-true".to_string(),
        Edition::M2,
    ));
    out
}

fn unary_position_skeletons() -> Vec<(String, String, String, Edition)> {
    let mut out = Vec::new();
    for (sk, good, bad) in m1_m2_unary_skeletons()
        .into_iter()
        .chain(call_unary_skeletons())
    {
        for edition in [Edition::M1, Edition::M2] {
            out.push((sk.to_string(), good.to_string(), bad.to_string(), edition));
        }
    }
    for (sk, good, bad) in m2_only_unary_skeletons() {
        out.push((
            sk.to_string(),
            good.to_string(),
            bad.to_string(),
            Edition::M2,
        ));
    }

    out.extend(prose_unary_skeletons());
    out
}

#[test]
fn unary_repairs_recheck_or_stay_prose_only_across_positions() {
    // REQ-901/902: for every skeleton proven valid in the given edition by
    // its `good` control, every structured repair attached to the `bad`
    // unary error must be complete on its own (applying the emitted actions
    // once yields a program passing `check_source`), or stay prose-only.
    let mut checked_repairs = 0usize;
    let mut checked_prose_only = 0usize;
    for (skeleton, good_expr, bad_expr, edition) in unary_position_skeletons() {
        let good = skeleton.replace("{{U}}", &good_expr);
        check_source(&good, edition).unwrap_or_else(|d| {
            panic!(
                "skeleton control must be valid: {good:?} -> {} {}",
                d.code, d.message
            )
        });
        let source = skeleton.replace("{{U}}", &bad_expr);
        let Err(diagnostic) = check_source(&source, edition) else {
            panic!("bad unary source must be rejected: {source:?} ({edition:?})");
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
    assert!(
        checked_repairs > 40,
        "expected broad unary repair coverage, got {checked_repairs}"
    );
    assert!(
        checked_prose_only > 12,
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

const RESULT_PRELUDE: &str = "variant PE { Bad }\nvariant OE { Oops }\nfn parse(b: Bool) -> Result<Int, PE> { if b { Result::Ok(1) } else { Result::Err(PE::Bad) } }\n";

fn check_result_pair(
    sig_plain: &str,
    body_plain: &str,
    sig_tpl: &str,
    body_tpl: &str,
) -> Diagnostic {
    let plain = format!("{RESULT_PRELUDE}{sig_plain} {{ {body_plain} }} fn main() {{}}");
    let tmpl = format!("{RESULT_PRELUDE}{sig_tpl} {{ {body_tpl} }} fn main() {{}}");
    let pd = check_source(&plain, Edition::M2).expect_err("plain Result case must fail");
    let td = check_source(&tmpl, Edition::M2).expect_err("template Result case must fail");
    assert_eq!(
        pd.code, td.code,
        "Result code mismatch: plain={plain} ({}) vs tpl={tmpl} ({} {})",
        pd.code, td.code, td.message
    );
    td
}

#[test]
fn uncalled_templates_share_result_constructor_codes() {
    // E1135: Result::Ok / Result::Err outside a Result Return/Tail context.
    for (prelude_body, tpl_body) in [
        (
            "let x = Result::Ok(1); print(x);",
            "let x = Result::Ok(1); print(x);",
        ),
        (
            "let x = Result::Err(PE::Bad); print(0);",
            "let x = Result::Err(PE::Bad); print(0);",
        ),
        (
            "let mut y = 0; y = Result::Ok(1); print(y);",
            "let mut y = 0; y = Result::Ok(1); print(y);",
        ),
        (
            "let x = if true { Result::Ok(1) } else { Result::Err(PE::Bad) }; print(x);",
            "let x = if true { Result::Ok(1) } else { Result::Err(PE::Bad) }; print(x);",
        ),
        ("print(Result::Ok(1));", "print(Result::Ok(1));"),
        (
            "let a = Result::Ok(1) + 1; print(a);",
            "let a = Result::Ok(1) + 1; print(a);",
        ),
    ] {
        let _ = tpl_body;
        check_result_pair(
            "fn f(b: Bool) -> Result<Int, PE>",
            prelude_body,
            "fn f<T: Copy>(t: T, b: Bool) -> Result<Int, PE>",
            prelude_body,
        );
        check_result_pair("fn g()", prelude_body, "fn g<T: Copy>(t: T)", prelude_body);
    }
    // Unit function tail / non-Result return / block tail with Result::Ok -> E1135.
    for (pb, tb) in [
        (
            "fn f() -> Int { Result::Ok(1) }",
            "fn f<T: Copy>(t: T) -> Int { Result::Ok(1) }",
        ),
        (
            "fn f() -> Bool { Result::Ok(true) }",
            "fn f<T: Copy>(t: T) -> Bool { Result::Ok(true) }",
        ),
        (
            "fn f() { Result::Ok(1) }",
            "fn f<T: Copy>(t: T) { Result::Ok(1) }",
        ),
        (
            "fn f() -> Result<Int, PE> { let z = { Result::Ok(1) }; z }",
            "fn f<T: Copy>(t: T) -> Result<Int, PE> { let z = { Result::Ok(1) }; z }",
        ),
        (
            "fn f(b: Bool) -> Result<Int, PE> { if b { Result::Bogus(1) } else { Result::Ok(0) } }",
            "fn f<T: Copy>(t: T, b: Bool) -> Result<Int, PE> { if b { Result::Bogus(1) } else { Result::Ok(0) } }",
        ),
        (
            "fn f() -> Result<Int, PE> { Result::Ok(true) }",
            "fn f<T: Copy>(t: T) -> Result<Int, PE> { Result::Ok(true) }",
        ),
        (
            "fn f() -> Result<Int, PE> { Result::Err(123) }",
            "fn f<T: Copy>(t: T) -> Result<Int, PE> { Result::Err(123) }",
        ),
    ] {
        let ps = format!("{RESULT_PRELUDE}{pb} fn main() {{}}");
        let ts = format!("{RESULT_PRELUDE}{tb} fn main() {{}}");
        let pd = check_source(&ps, Edition::M2).expect_err("plain Result mismatch rejected");
        let td = check_source(&ts, Edition::M2).expect_err("template Result mismatch rejected");
        assert_eq!(
            pd.code, td.code,
            "pair mismatch:\n  plain: {pb} -> {pd:?}\n  tpl: {tb} -> {td:?}"
        );
    }
}

#[test]
fn uncalled_templates_share_result_exit_codes() {
    // E1130 (store concrete Result) and E1131 (discard concrete Result).
    for (body, expected) in [
        ("let r = parse(true); print(0);", "E1130"),
        ("print(parse(true));", "E1131"),
        ("discard parse(true);", "E1131"),
        ("parse(true);", "E1131"),
        ("fn_consume();", "E1130"),
    ] {
        if body == "fn_consume();" {
            continue;
        }
        let psrc = format!("{RESULT_PRELUDE}fn f(b: Bool) {{ {body} }} fn main() {{}}");
        let tsrc =
            format!("{RESULT_PRELUDE}fn f<T: Copy>(t: T, b: Bool) {{ {body} }} fn main() {{}}");
        let pd = check_source(&psrc, Edition::M2).expect_err("plain Result exit rejected");
        let td = check_source(&tsrc, Edition::M2).expect_err("template Result exit rejected");
        assert_eq!(pd.code, expected, "unexpected plain code: {psrc} -> {pd:?}");
        assert_eq!(
            pd.code, td.code,
            "template exit code mismatch for {body}: {td:?}"
        );
    }

    // Positive controls: valid Result templates check cleanly both uncalled and instantiated.
    let positive = [
        "variant PE { Bad } fn make<T: Copy>(t: T, b: Bool) -> Result<Int, PE> { if b { Result::Ok(1) } else { Result::Err(PE::Bad) } } fn main() {}",
        "variant PE { Bad } fn make<T: Copy>(t: T, b: Bool) -> Result<Int, PE> { if b { Result::Ok(1) } else { Result::Err(PE::Bad) } } fn main() { match make(1, true) { Result::Ok(n) => { print(n); }, Result::Err(e) => { print(0); } } }",
        "variant PE { Bad } fn parse(b: Bool) -> Result<Int, PE> { if b { Result::Ok(1) } else { Result::Err(PE::Bad) } } fn q<T: Copy>(t: T, b: Bool) -> Result<Int, PE> { let n = parse(b)?; Result::Ok(n) } fn main() { match q(0, true) { Result::Ok(n) => { print(n); }, Result::Err(e) => { print(0); } } }",
    ];
    for src in positive {
        check_source(src, Edition::M2)
            .unwrap_or_else(|d| panic!("positive Result program must check: {src} -> {d:?}"));
    }
}

#[test]
fn uncalled_templates_share_option_case_context_rules() {
    let negative: Vec<(&str, &str)> = vec![
        (
            "fn f() -> Int { let x = Option::None; 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x = Option::None; 1 }",
        ),
        (
            "fn f() { let x = Option::None; }",
            "fn f<T: Copy>(t: T) { let x = Option::None; }",
        ),
        (
            "fn f() { let x = if true { Option::None } else { Option::Some(1) }; }",
            "fn f<T: Copy>(t: T) { let x = if true { Option::None } else { Option::Some(1) }; }",
        ),
        (
            "fn f() -> Int { let x: Option<Int> = Option::Some(true); 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x: Option<Int> = Option::Some(true); 1 }",
        ),
        (
            "fn f() -> Option<Int> { Option::Some(true) }",
            "fn f<T: Copy>(t: T) -> Option<Int> { Option::Some(true) }",
        ),
        (
            "fn f() -> Int { let x: Option<Bool> = Option::Some(3); 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x: Option<Bool> = Option::Some(3); 1 }",
        ),
        (
            "fn f() -> Int { let x: Option<Int> = Option::None(1); 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x: Option<Int> = Option::None(1); 1 }",
        ),
        (
            "fn f() -> Int { let x: Option<Int> = Option::None(); 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x: Option<Int> = Option::None(); 1 }",
        ),
        (
            "fn f() -> Int { let x: Option<Int> = Option::Some; 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x: Option<Int> = Option::Some; 1 }",
        ),
        (
            "fn f() -> Int { let x = Option::Bogus(1); 1 }",
            "fn f<T: Copy>(t: T) -> Int { let x = Option::Bogus(1); 1 }",
        ),
    ];
    for (plain_fn, tmpl_fn) in negative {
        let ps = format!("{plain_fn} fn main() {{}}");
        let ts = format!("{tmpl_fn} fn main() {{}}");
        let pd = check_source(&ps, Edition::M2).expect_err("plain Option case rejected");
        let td = check_source(&ts, Edition::M2).expect_err("template Option case rejected");
        assert_eq!(
            pd.code, td.code,
            "Option case code mismatch:
  plain: {plain_fn} -> {pd:?}
  tmpl: {tmpl_fn} -> {td:?}"
        );
    }

    let positive = [
        "fn f<T: Copy>(t: T) -> Option<T> { Option::None } fn main() {}",
        "fn f<T: Copy>(t: T) -> Option<T> { Option::None } fn main() { match f(1) { Option::Some(v) => { print(v); }, Option::None => { print(0); } } }",
        "fn f<T: Copy>(t: T, x: Int) -> Option<Int> { let o = Option::Some(x); o } fn main() {}",
        "fn f<T: Copy>(t: T, b: Bool) -> Option<Int> { if b { Option::None } else { Option::Some(2) } } fn main() {}",
        "fn f<T: Copy>(t: T, o: Option<T>) -> Option<T> { o } fn main() { match f(true, Option::Some(false)) { Option::Some(v) => { print(v); }, Option::None => { print(0); } } }",
    ];
    for src in positive {
        check_source(src, Edition::M2)
            .unwrap_or_else(|d| panic!("positive Option template must check: {src} -> {d:?}"));
    }
}
