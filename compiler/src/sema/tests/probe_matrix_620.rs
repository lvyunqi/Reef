//! Differential probe matrix: non-`T` statement fragments placed inside an
//! outer scope that ALSO binds a `T` value (`t: T` parameter and `tv: T` local).
//! Because each fragment itself touches only non-`T` bindings (`b`, `n`, `p`,
//! and its own fresh `let` locals), every statement in the fragment is
//! plain-safe and must produce the exact same diagnostic (code, message,
//! reason, help, location, repairs) as the identical plain function — never
//! reading a placeholder `Int` from `tv` or guessing an outer type.

use crate::diag::{Diagnostic, RepairAction};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repairs_of(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            RepairAction::Replace { start, end, text } => {
                format!("replace({}:{})={text}", start, end)
                    .replace(&start.to_string(), "s")
                    .replace(&end.to_string(), "e")
            }
            RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

// Simpler offset-independent repair comparison (only text matters for exact text diff)
fn repair_texts(d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            RepairAction::Replace { text, .. } => format!("replace:{text}"),
            RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn diff_one(prelude: &str, wrap: &str, frag: &str) -> Option<String> {
    // Both plain and template have parameters `b: Bool, n: Int, p: Point`.
    // Template additionally has `t: T` and `-> T` tail `t`.
    let plain_body = wrap.replace("@", &format!("{frag}\n        0"));
    let gen_body = wrap.replace("@", &format!("{frag}\n        t"));
    let plain_src = format!(
        "{prelude}\nfn probe(b: Bool, n: Int, p: Point) -> Int {{\n    {plain_body}\n}}\nfn main() {{}}\n"
    );
    let gen_src = format!(
        "{prelude}\nfn probe<T: Copy>(t: T, b: Bool, n: Int, p: Point) -> T {{\n    {gen_body}\n}}\nfn main() {{}}\n"
    );
    match (check_m2(&plain_src), check_m2(&gen_src)) {
        (Err(dp), Err(dg)) => {
            let mut reasons = Vec::new();
            if dp.code != dg.code {
                reasons.push(format!("code {} vs {}", dp.code, dg.code));
            }
            if dp.message != dg.message {
                reasons.push(format!("msg {:?} vs {:?}", dp.message, dg.message));
            }
            if dp.help != dg.help {
                reasons.push(format!("help {:?} vs {:?}", dp.help, dg.help));
            }
            // Column comparison only when fragment is on its own line in both:
            // Since plain has extra `t: T` on signature line only and wrap is on line 2 in both,
            // locations match whenever the fragment's line has identical text before the error token.
            if dp.location.line != dg.location.line || dp.location.column != dg.location.column {
                reasons.push(format!("loc {:?} vs {:?}", dp.location, dg.location));
            }
            if repair_texts(&dp) != repair_texts(&dg) {
                reasons.push(format!(
                    "repairs {:?} vs {:?}",
                    repair_texts(&dp),
                    repair_texts(&dg)
                ));
            }
            if reasons.is_empty() {
                None
            } else {
                Some(format!(
                    "frag=`{frag}` wrap=`{wrap}` -> {}",
                    reasons.join(" | ")
                ))
            }
        }
        (Ok(()), Ok(())) => None,
        (a, b) => Some(format!(
            "frag=`{frag}` wrap=`{wrap}` -> plain_ok={} gen_ok={} (a={a:?} b={b:?})",
            a.is_ok(),
            b.is_ok()
        )),
    }
}

const PRELUDE: &str = "record Point { x: Int, y: Int }\nrecord Wrap { inner: Point, ok: Bool }\nvariant Color { Red, Green(Int) }\nvariant ErrKind { Bad, Worse }\nfn u() {}\nfn one() -> Int { 1 }\nfn flag_fn() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_pt(p: Point) -> Int { p.x }\nfn take_pair(a: Int, b: Bool) -> Int { a }\nfn id_g<U: Copy>(v: U) -> U { v }\nfn parse_res(b: Bool) -> Result<Int, ErrKind> {\n    if b { Result::Ok(5) } else { Result::Err(ErrKind::Bad) }\n}\n";

#[test]
fn non_t_fragments_in_t_outer_scopes_match_plain_checker() {
    let frags = [
        // Basic literals, binary/unary operators, unit calls, print
        "let a = missing;",
        "let a: Int = true;",
        "let a: Bool = 1;",
        "let a: Int = u();",
        "let a = u();",
        "let a: Int = print(1);",
        "let a = print(1);",
        "let a: Int = \"hi\";",
        "let a: Int = 1 + true;",
        "let a: Int = true + 1;",
        "let a: Bool = 1 < true;",
        "let a: Bool = true == 1;",
        "let a: Bool = 1 == 1; let b2: Int = a;",
        "let a = -b;",
        "let a = !n;",
        "let a = (n); let b2: Bool = a;",
        "print(b);",
        "print(u());",
        "print(n, b);",
        "print(\"ok\", n);",
        "let s = \"hello\";",
        // Assignment / mutability / shadowing with inner fresh names
        "let mut m = 1; m = true;",
        "let mut m = true; m = 1;",
        "let mut m = 1; m = u();",
        "let m = 1; m = 2;",
        "m2_undefined = 1;",
        "n = 2;",
        "b = true;",
        "Point = n;",
        "Color = n;",
        "take_int = 1;",
        "let b = 1; let b = 2;",
        "let b = 1; let mut b = 2; b = true;",
        // Blocks and scope boundaries
        "{ let b = true; let b = 1; }",
        "{ let z = 1; } let q: Int = z;",
        "{ let z = 1; { let z = 2; print(z); } print(z); }",
        "{ missing_in_block; }",
        // If / while / loop statements (non-T conditions and bodies)
        "if n { print(1); }",
        "if b { print(n); } else { print(b); }",
        "if print(1) { print(1); }",
        "if print(missing) { print(1); }",
        "if (print(1)) { print(1); }",
        "while 1 { print(1); }",
        "while print(1) { print(1); }",
        "loop { break; }",
        "loop { continue; }",
        "break;",
        "continue;",
        "if b { break; }",
        "loop { let k = missing; }",
        "while b { n = 1; }",
        // Calls (plain functions, records, variants, templates as non-T calls?)
        "let r = take_int(true);",
        "let r = take_int(1, 2);",
        "let r = take_int();",
        "let r = take_int(missing);",
        "let r = take_int(n, missing2);",
        "let r = take_pair(1, 2);",
        "let r = take_pair(missing, false);",
        "let r = take_pair(true, missing2);",
        "let r = u(1);",
        "let r = u(1, 2);",
        "let r = unknown_fn(1);",
        "let r = unknown_fn(missing);",
        "let r = Color(1);",
        "let r = Color();",
        "let r = Point(1, true);",
        "let r = Point(1);",
        "let r = Point();",
        "let r = b();",
        "let r = n(1);",
        "let r = p(1);",
        // Record construction, field projection
        "let q = Point(x: 1, y: true);",
        "let q = Point(y: 2, x: 1);",
        "let q = Point(x: 1, x: 2, y: 3);",
        "let q = Point(x: 1);",
        "let q = Point(z: 1, x: 2);",
        "let q = Point(x: 1, z: 2);",
        "let q = Point(x: true, z: 2);",
        "let q = Point(x: u(), y: 1);",
        "let q: Point = 1;",
        "let q: Int = Point(x: 1, y: 2);",
        "let f = p.missing_field;",
        "let f = n.x;",
        "let f = b.x;",
        "let f = Color::Red.x;",
        "let w = Wrap(inner: p, ok: true);\n    let f = w.inner.x;",
        // Case constructors, Option, Result, match
        "let c: Color = Color::Green(true);",
        "let c: Color = Color::Red(1);",
        "let c: Color = Color::Red();",
        "let c: Color = Color::Green;",
        "let c: Color = Color::Nope;",
        "let c = NopeVar::A;",
        "let o: Option<Int> = Option::Some(true);",
        "let o: Option<Int> = Option::None;",
        "let o = Option::None;",
        "let o: Option<Int> = None;",
        "let o: Option<Int> = Some(1);",
        "let o = Some(1);",
        "let o: Option<Option<Int>> = Option::Some(Option::None);",
        "let o: Int = Option::Some(1);",
        "let r: Int = parse_res(b);",
        "let r = parse_res(b);",
        "let r = parse_res(b)?;",
        "let r = 1?;",
        "discard u();",
        "discard 1;",
        "discard print(1);",
        "discard (print(1));",
        "u();",
        "1;",
        "true;",
        "p;",
        "Point(x: 1, y: 2);",
        "Option::Some(1);",
        "match n { 1 => { print(1); } _ => { print(2); } }",
        "match n { 1 => { print(1); } 1 => { print(2); } }",
        "match n { true => { print(1); } _ => { print(2); } }",
        "match n { _ => { print(1); } 1 => { print(2); } }",
        "match n { 1 => { missing_a; } _ => { missing_b; } }",
        "match b { true => { print(1); } }",
        "match b { true => { print(1); } false => { print(2); } }",
        "match b { _ => { print(1); } }",
        "match b { 1 => { print(1); } false => { print(2); } }",
        "match p { _ => { print(1); } }",
        "match u() { _ => { print(1); } }",
        "match Color::Red { Color::Red => { print(1); } }",
        "match Color::Green(1) { Color::Red => { print(1); } Color::Green(v) => { print(v); } }",
        "match Color::Green(1) { Color::Red => { print(1); } Color::Green => { print(1); } }",
        "match Color::Green(1) { Color::Red => { print(1); } Color::Green(_) => { print(1); } }",
        "match opt_none() { Option::None => { print(1); } }",
        // Nested non-T expressions in inner blocks/if branches (multi-line positions)
        "if b {\n        let x: Int = true;\n    }",
        "if b {\n        missing_stmt;\n    }",
        "while b {\n        let x: Bool = 1;\n    }",
        "loop {\n        discard 1;\n        break;\n    }",
        "let x: Int = {\n        let y: Bool = 1;\n        1\n    };",
        "let x: Int = {\n        let y = 2;\n        y\n    };",
        "let x: Bool = { true };",
        "let x: Bool = { 1 };",
        "let x = { u() };",
        // Discarded position of if/match/block inside statement
        "let _d = if b { 1 } else { 2 };",
        "if b { 1 } else { 2 };",
        "{ 1 };",
        "match b { true => { 1 } false => { 2 } };",
        "let x = if b { 1 } else { true };",
        "let x = if b { 1 };",
        "let x = if true { u() } else { u() };",
        "let x: Int = if b { 1 } else { true };",
        // `?` on Result in a non-Result returning plain function (E1133) —
        // excluded for gen because template returns T (E1133 via label vs Int label differ).
    ];
    let _ = repair_texts;
    let wraps = [
        "// top\n    @",
        "{ @ }",
        "if b {\n        @\n    }",
        "loop {\n        @\n        break;\n    }",
    ];
    let mut failures = Vec::new();
    let mut total = 0usize;
    for wrap in wraps {
        for frag in &frags {
            total += 1;
            if let Some(d) = diff_one(PRELUDE, wrap, frag) {
                failures.push(d);
            }
        }
    }
    let _ = repairs_of;
    panic!(
        "PROBE620 total={total} mismatches={} (first 80 shown):\n{}",
        failures.len(),
        failures
            .iter()
            .take(80)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// Helper referenced in a fragment; declare via prelude extension inside test if needed.
#[allow(dead_code)]
fn unused_guard() -> &'static str {
    "fn opt_none() -> Option<Int> { Option::None }\n"
}
