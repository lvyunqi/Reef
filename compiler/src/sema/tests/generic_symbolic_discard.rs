//! Regression tests for implicit-discard (`E1112`) of symbolic `T` values in
//! template precheck, plus a differential matrix verifying that non-`T`
//! statement fragments inside outer scopes that also bind `T` report the exact
//! same diagnostics as identical plain functions.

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

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected")
}

#[test]
fn implicit_discard_of_t_value_is_e1112_at_definition() {
    for (ret, tail, frag) in [
        ("T", "t", "{ t }"),
        ("T", "t", "{ (t) }"),
        ("Int", "1", "{ t }"),
        ("T", "t", "if b { t } else { t }"),
        ("T", "t", "{ if b { t } else { t } }"),
        ("T", "t", "loop { continue; }"),
        ("Int", "0", "loop { continue; }"),
    ] {
        let src = format!(
            "fn f<T: Copy>(t: T, b: Bool) -> {ret} {{\n    {frag}\n    {tail}\n}}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1112, "frag=`{frag}` ret={ret}: {d:?}");
        if frag != "loop { continue; }" || ret == "T" {
            assert!(
                !d.message.contains("`Int`"),
                "E1112 on T value must not fake Int type name: {}",
                d.message
            );
            assert!(
                !d.help.contains("print"),
                "T value cannot be printed (`Copy` does not imply printable): {}",
                d.help
            );
        }
    }

    let src = "fn f<T: Copy>(t: T, o: Option<T>) -> T {\n    { o }\n    t\n}\nfn main() {}\n";
    let d = err_m2(src);
    assert_eq!(d.code, codes::E1112, "{d:?}");
    assert!(d.message.contains("Option<T>"), "{}", d.message);

    let src = "fn f<T: Copy>(t: T, b: Bool) -> T {\n    { t + missing }\n    t\n}\nfn main() {}\n";
    let d = err_m2(src);
    assert_eq!(
        d.code,
        codes::E1001,
        "inner undefined name beats E1112: {d:?}"
    );
}

#[test]
fn discarded_symbolic_value_return_suggestion_only_when_return_type_matches() {
    let d1 = err_m2("fn f<T: Copy>(t: T) -> T {\n    { t }\n    t\n}\nfn main() {}\n");
    assert_eq!(d1.code, codes::E1112, "{d1:?}");
    assert!(d1.help.contains("return it"), "{}", d1.help);

    let d2 =
        err_m2("fn f<T: Copy>(t: T) -> T {\n    { Option::Some(t) }\n    t\n}\nfn main() {}\n");
    assert_eq!(d2.code, codes::E1112, "{d2:?}");
    assert!(!d2.help.contains("return it"), "{}", d2.help);
}

#[test]
fn option_some_diverging_payload_implicit_discard_matches_plain_checker() {
    for frag in [
        "if b { Option::Some({ return tv; }) }",
        "if b { Option::Some({ loop {} }) }",
        "if b { (Option::Some({ return tv; })) }",
        "{ Option::Some({ return tv; }) }",
        "Option::Some({ return tv; });",
    ] {
        let plain_src =
            format!("fn f(tv: Int, b: Bool) -> Int {{\n    {frag}\n    tv\n}}\nfn main() {{}}\n");
        let tmpl_src = format!(
            "fn f<T: Copy>(tv: T, b: Bool) -> T {{\n    {frag}\n    tv\n}}\nfn main() {{}}\n"
        );
        let dp = err_m2(&plain_src);
        let dt = err_m2(&tmpl_src);
        assert_eq!(dp.code, codes::E1112, "plain control: {plain_src}: {dp:?}");
        assert_eq!(
            dt.code, dp.code,
            "template E1112 parity for `{frag}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.message, dp.message,
            "E1112 message parity for `{frag}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.line, dp.location.line,
            "E1112 line parity for `{frag}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.location.column, dp.location.column,
            "E1112 column parity for `{frag}`: {dt:?} vs {dp:?}"
        );
        assert_eq!(
            dt.help, dp.help,
            "E1112 help parity for `{frag}`: {dt:?} vs {dp:?}"
        );
    }
}

#[test]
fn option_some_diverging_payload_non_discarded_positions_still_accepted() {
    let cases = [
        (
            "fn f(tv: Int, b: Bool) -> Int { if b { discard Option::Some({ return tv; }); }\n    tv }",
            "fn f<T: Copy>(tv: T, b: Bool) -> T { if b { discard Option::Some({ return tv; }); }\n    tv }",
        ),
        (
            "fn f(tv: Int, b: Bool) -> Int { discard Option::Some({ loop {} });\n    tv }",
            "fn f<T: Copy>(tv: T, b: Bool) -> T { discard Option::Some({ loop {} });\n    tv }",
        ),
        (
            "fn f(tv: Int, b: Bool) -> Int { let x = Option::Some({ return tv; });\n    discard x;\n    tv }",
            "fn f<T: Copy>(tv: T, b: Bool) -> T { let x = Option::Some({ return tv; });\n    discard x;\n    tv }",
        ),
        (
            "fn f(tv: Int) -> Option<Int> { Option::Some({ return tv; }) }",
            "fn f<T: Copy>(tv: T) -> Option<Int> { Option::Some({ return tv; }) }",
        ),
    ];
    for (plain_src, tmpl_src) in cases {
        let plain_src = format!("{plain_src}\nfn main() {{}}\n");
        let tmpl_src = format!("{tmpl_src}\nfn main() {{}}\n");
        check_m2(&plain_src)
            .unwrap_or_else(|d| panic!("plain control unexpectedly rejected: {plain_src}: {d:?}"));
        check_m2(&tmpl_src)
            .unwrap_or_else(|d| panic!("legal template rejected: {tmpl_src}: {d:?}"));
    }
}

#[test]
fn option_some_diverging_payload_non_discarded_positions_still_accepted() {
    let cases = [
        (
            "fn f(tv: Int, b: Bool) -> Int { if b { discard Option::Some({ return tv; }); }\n    tv }",
            "fn f<T: Copy>(tv: T, b: Bool) -> T { if b { discard Option::Some({ return tv; }); }\n    tv }",
        ),
        (
            "fn f(tv: Int, b: Bool) -> Int { let x = Option::Some({ return tv; });\n    discard x;\n    tv }",
            "fn f<T: Copy>(tv: T, b: Bool) -> T { let x = Option::Some({ return tv; });\n    discard x;\n    tv }",
        ),
        (
            "fn f(tv: Int, b: Bool) -> Option<Int> { Option::Some({ return tv; }) }",
            "fn f<T: Copy>(tv: T, b: Bool) -> Option<T> { Option::Some({ return tv; }) }",
        ),
    ];
    for (plain_src, tmpl_src) in cases {
        let plain_src = format!("{plain_src}\nfn main() {{}}\n");
        let tmpl_src = format!("{tmpl_src}\nfn main() {{}}\n");
        check_m2(&plain_src)
            .unwrap_or_else(|d| panic!("plain control unexpectedly rejected: {plain_src}: {d:?}"));
        check_m2(&tmpl_src)
            .unwrap_or_else(|d| panic!("legal template rejected: {tmpl_src}: {d:?}"));
    }
}

#[test]
fn symbolic_discard_rejected_even_in_uncalled_template() {
    let src = "fn unused<T: Copy>(t: T) {\n    { t }\n}\nfn main() {}\n";
    let d = err_m2(src);
    assert_eq!(d.code, codes::E1112, "{d:?}");
}

const PRELUDE: &str = "record Point { x: Int, y: Int }\nrecord Wrap { inner: Point, ok: Bool }\nvariant Color { Red, Green(Int) }\nvariant ErrKind { Bad, Worse }\nfn opt_none() -> Option<Int> { Option::None }\nfn u() {}\nfn one() -> Int { 1 }\nfn flag_fn() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_pt(p: Point) -> Int { p.x }\nfn take_pair(a: Int, b: Bool) -> Int { a }\nfn id_g<U: Copy>(v: U) -> U { v }\nfn parse_res(b: Bool) -> Result<Int, ErrKind> {\n    if b { Result::Ok(5) } else { Result::Err(ErrKind::Bad) }\n}\n";

fn non_t_fragments() -> Vec<&'static str> {
    vec![
        "let a = missing;",
        "let a: Int = true;",
        "let a: Bool = 1;",
        "let a: Int = u();",
        "let a = u();",
        "let a: Int = print(1);",
        "let a = print(1);",
        "let a: Int = 1 + true;",
        "let a: Int = true + 1;",
        "let a: Bool = 1 < true;",
        "let a: Bool = true == 1;",
        "let a = -b;",
        "let a = !n;",
        "print(b);",
        "print(u());",
        "print(n, b);",
        "print(\"ok\", n);",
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
        "{ let b = true; let b = 1; }",
        "{ let z = 1; } let q: Int = z;",
        "{ let _m = missing_in_block; }",
        "if n { print(1); }",
        "if b { print(n); } else { print(b); }",
        "if print(1) { print(1); }",
        "if print(missing) { print(1); }",
        "if (print(1)) { print(1); }",
        "while 1 { print(1); }",
        "while print(1) { print(1); }",
        "loop { break; }",
        "if b { break; }",
        "while b { n = 1; }",
        "let r = take_int(true);",
        "let r = take_int(1, 2);",
        "let r = take_int();",
        "let r = take_int(missing);",
        "let r = take_int(n, missing2);",
        "let r = take_pair(1, 2);",
        "let r = take_pair(missing, false);",
        "let r = take_pair(true, missing2);",
        "let r = u(1);",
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
        "let q = Point(x: 1, y: true);",
        "let q = Point(y: 2, x: 1);",
        "let q = Point(x: 1, x: 2, y: 3);",
        "let q = Point(x: 1);",
        "let q = Point(z: 1, x: 2);",
        "let q = Point(x: true, z: 2);",
        "let q = Point(x: u(), y: 1);",
        "let q: Point = 1;",
        "let q: Int = Point(x: 1, y: 2);",
        "let f = p.missing_field;",
        "let f = n.x;",
        "let f = Color::Red.x;",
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
        "let o = Some(1);",
        "let o: Int = Option::Some(1);",
        "let r: Int = parse_res(b);",
        "let r = parse_res(b);",
        "discard u();",
        "discard 1;",
        "discard print(1);",
        "discard (print(1));",
        "u();",
        "let _one = 1;",
        "{ true }",
        "{ p }",
        "{ Point(x: 1, y: 2) }",
        "{ Option::Some(1) }",
        "match n { 1 => { print(1); }, _ => { print(2); } }",
        "match n { true => { print(1); }, _ => { print(2); } }",
        "match b { true => { print(1); } }",
        "match b { _ => { print(1); } }",
        "match p { _ => { print(1); } }",
        "match u() { _ => { print(1); } }",
    ]
}

fn repair_texts(d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { text, .. } => format!("replace:{text}"),
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

#[test]
fn unreachable_tail_after_infinite_loop_rejects_symbolic_and_concrete_tails_with_e1112() {
    let plain = "fn f() -> Int {\n    loop { continue; }\n    0\n}\nfn main() {}\n";
    let gen_src = "fn f<T: Copy>(t: T) -> T {\n    loop { continue; }\n    t\n}\nfn main() {}\n";
    let dp = err_m2(plain);
    let dg = err_m2(gen_src);
    assert_eq!(dp.code, codes::E1112);
    assert_eq!(dg.code, codes::E1112);
    assert_eq!(dp.location.line, dg.location.line);
    assert_eq!(dp.location.column, dg.location.column);
    assert_eq!(dp.reason, dg.reason);
}

#[test]
fn non_t_fragments_in_t_outer_scopes_match_plain_checker() {
    // Wrappers keep the `@` fragment on line(s) whose leading text is identical
    // in plain and template sources, and place the tail after a newline.
    let wraps = [
        ("@\n    0", "@\n    t"),
        (
            "if b {\n        @\n    }\n    0",
            "if b {\n        @\n    }\n    t",
        ),
        (
            "loop {\n        @\n        break;\n    }\n    0",
            "loop {\n        @\n        break;\n    }\n    t",
        ),
    ];
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (pw, gw) in wraps {
        for pf in non_t_fragments() {
            total += 1;
            let pb = pw.replace('@', pf).replace('\n', "\n    ");
            let gb = gw.replace('@', pf).replace('\n', "\n    ");
            let plain_src = format!(
                "{PRELUDE}\nfn probe(b: Bool, n: Int, p: Point) -> Int {{\n    {pb}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{PRELUDE}\nfn probe<T: Copy>(t: T, b: Bool, n: Int, p: Point) -> T {{\n    {gb}\n}}\nfn main() {{}}\n"
            );
            match (check_m2(&plain_src), check_m2(&gen_src)) {
                (Err(dp), Err(dg)) => {
                    if dp.code != dg.code
                        || dp.message != dg.message
                        || dp.help != dg.help
                        || dp.location != dg.location
                        || repair_texts(&dp) != repair_texts(&dg)
                    {
                        failures.push(format!(
                            "frag `{pf}` wrap `{pw}`:\n  plain: {dp:?}\n  gen:   {dg:?}"
                        ));
                    }
                }
                (Ok(()), Ok(())) => {}
                (a, b) => failures.push(format!(
                    "frag `{pf}` wrap `{pw}` plain_ok={} gen_ok={}",
                    a.is_ok(),
                    b.is_ok()
                )),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{total} cases, {} mismatches:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
