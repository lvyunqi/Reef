//! Three-suite generic precheck test matrix (review section 5.2) and
//! never-argument differential tests (review P2-03 / section 6):
//!
//! 1. Legal definitions MUST pass at definition time, even when uncalled.
//! 2. Illegal definitions MUST fail at definition time (uncalled too) with
//!    the expected diagnostic code and exact source location (line + column).
//! 3. Instantiation consistency: every accepted template must pass ordinary
//!    checking of every supported `Copy` monomorphization.
//!
//! Never-completing arguments are cross-checked against an equivalent
//! non-generic function with a concrete parameter type so generic precheck
//! and ordinary argument rules agree on never vs unit vs value arguments.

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

fn ok_m2(source: &str) {
    if let Err(d) = check_m2(source) {
        panic!(
            "expected M2 program to check, got {} at L{}:{}: {} | help={}\nsource:\n{}",
            d.code, d.location.line, d.location.column, d.message, d.help, source
        );
    }
}

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected")
}

/// Asserts `code` at exact `(line, column)` where `column` is the 1-based
/// position of `needle` on 1-based line `line`.
fn assert_err_at_token(source: &str, code: &str, line: u64, needle: &str) -> Diagnostic {
    let d = err_m2(source);
    assert_eq!(
        d.code, code,
        "expected {code}, got {} at L{}:{} ({})\nsource:\n{source}",
        d.code, d.location.line, d.location.column, d.message
    );
    let line_text = source
        .lines()
        .nth((line - 1) as usize)
        .unwrap_or_else(|| panic!("source has fewer than {line} lines:\n{source}"));
    let col = line_text
        .find(needle)
        .unwrap_or_else(|| panic!("line {line} has no {needle:?}: {line_text:?}"))
        as u64
        + 1;
    assert_eq!(
        (d.location.line, d.location.column),
        (line, col),
        "expected L{line}:{col} (token {needle:?}), got L{}:{}: {}\nsource:\n{source}",
        d.location.line,
        d.location.column,
        d.message
    );
    d
}

// ---------------------------------------------------------------------------
// Suite 1: Legal definitions (must pass at definition time, called or uncalled)
// ---------------------------------------------------------------------------

#[test]
fn suite_legal_definitions_pass_even_when_uncalled() {
    struct LegalCase {
        prelude: &'static str,
        tmpl: &'static str,
        call: &'static str,
    }

    let cases = [
        // P1-01: symbolic `T` through nested blocks, if and match in `-> T`.
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T) -> T { { t } }",
            call: "discard f(1); discard f(true);",
        },
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T, b: Bool) -> T { if b { { t } } else { if !b { t } else { t } } }",
            call: "discard f(1, true); discard f(true, false);",
        },
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T, o: Option<T>) -> T { match o { Option::Some(v) => { v }, Option::None => { { t } } } }",
            call: "discard f(1, Option::Some(2)); discard f(true, Option::None);",
        },
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T, b: Bool) -> T { if b { return t; } { t } }",
            call: "discard f(1, true); discard f(true, false);",
        },
        // Diverging branch alongside completing symbolic branch: branch value
        // type is `T` (from the completing branch), not Never and not Int.
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T, b: Bool) -> T { if b { { return t; } } else { { t } } }",
            call: "discard f(1, true); discard f(true, false);",
        },
        // P1-02: inner generic calls with concrete non-Int arguments in symbolic positions.
        LegalCase {
            prelude: "fn id<U: Copy>(v: U) -> U { v }\n",
            tmpl: "fn f<T: Copy>(t: T) -> Bool { id(true) }",
            call: "discard f(1);",
        },
        LegalCase {
            prelude: "record Point { x: Int, y: Int }\nfn id<U: Copy>(v: U) -> U { v }\n",
            tmpl: "fn f<T: Copy>(t: T, p: Point) -> Point { id(p) }",
            call: "let p = f(1, Point(x: 1, y: 2)); print(p.x);",
        },
        LegalCase {
            prelude: "variant Color { Red, Green }\nfn id<U: Copy>(v: U) -> U { v }\n",
            tmpl: "fn f<T: Copy>(t: T) -> Color { id(Color::Red) }",
            call: "discard f(1);",
        },
        // P2-01: concrete locals and operators inside symbolic return templates.
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T) -> Int { { let a = 1; a + 2 } }",
            call: "print(f(1)); print(f(true));",
        },
        // P2-02: Option::None and nested Option::None from target type.
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(x: Option<T>) -> Option<T> { let mut y = x; y = Option::None; y }",
            call: "discard f(Option::Some(1)); discard f(Option::Some(true));",
        },
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(x: Option<Option<T>>) -> Option<Option<T>> { let mut y: Option<Option<T>> = x; y = Option::None; y = Option::Some(Option::None); y }",
            call: "discard f(Option::Some(Option::Some(1)));",
        },
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(x: T) -> Option<Option<T>> { let y: Option<Option<T>> = Option::Some(Option::None); y }",
            call: "discard f(1); discard f(true);",
        },
        // Regression for `find_unknown_var`: a block argument passed to a
        // generic call is scanned by `find_unknown_var_in_block`, which records
        // unannotated `let a = t;` with `ty: None` in its temporary env. `a` IS
        // bound and must never be reported as undefined `E1001`.
        LegalCase {
            prelude: "fn first<U: Copy>(x: U, y: U) -> U { x }\n",
            tmpl: "fn f<T: Copy>(t: T) -> T { first({ let a = t; a }, t) }",
            call: "print(f(3)); print(f(true));",
        },
        // Diverging condition stops statement reachability (P1-03).
        LegalCase {
            prelude: "",
            tmpl: "fn f<T: Copy>(t: T) -> Int { let x = if ({ loop {} }) { 1 } else { 2 }; }",
            call: "",
        },
        // Never-argument in symbolic template whose type comes from another arg.
        LegalCase {
            prelude: "fn first<U: Copy>(x: U, y: U) -> U { x }\n",
            tmpl: "fn f<T: Copy>(t: T) -> T { first(t, { loop {} }) }",
            call: "discard f(1); discard f(true);",
        },
    ];

    for case in &cases {
        // Definition alone, uncalled: must pass with fn main() {}.
        let uncalled = format!("{}{}\nfn main() {{}}\n", case.prelude, case.tmpl);
        ok_m2(&uncalled);
        // With monomorphizing calls.
        if !case.call.is_empty() {
            let called = format!(
                "{}{}\nfn main() {{\n    {}\n}}\n",
                case.prelude, case.tmpl, case.call
            );
            ok_m2(&called);
        }
    }
}

// ---------------------------------------------------------------------------
// Suite 2: Illegal definitions (fail at definition time with code + location)
// ---------------------------------------------------------------------------

#[test]
fn suite_illegal_definitions_fail_with_exact_code_and_location_when_uncalled() {
    struct BadCase {
        prelude: &'static str,
        src: &'static str,
        code: &'static str,
        line: u64,
        needle: &'static str,
    }

    let cases = [
        // P1-01: returning `T` where concrete `Int` is declared (direct, nested block, if).
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    val\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    { val }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T, flag: Bool) -> Int {\n    if flag { val } else { 0 }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T, o: Option<T>) -> Int {\n    match o { Option::Some(v) => { val }, Option::None => { val } }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        // Reverse direction: returning concrete `Int` from `-> T` (uncalled!).
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> T {\n    0\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "0",
        },
        // `return val;` inside a template returning concrete `Int`.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    return val;\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        // Annotated `let` of type `T` initialized with concrete `Int` literal.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) {\n    let item: T = 1;\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "item",
        },
        // P2-01: parameter shadowing and same-block duplicate let in uncalled generics.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) {\n    let val = 1;\n}\nfn main() {}",
            code: codes::E1009,
            line: 2,
            needle: "val",
        },
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) {\n    {\n        let val = 1;\n    }\n}\nfn main() {}",
            code: codes::E1009,
            line: 3,
            needle: "val",
        },
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) {\n    let item: T = val;\n    let item = 2;\n}\nfn main() {}",
            code: codes::E1009,
            line: 3,
            needle: "item",
        },
        // Concrete operator on `T` reports E1137 at the operator token `+`.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    val + 1\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "+",
        },
        // `T` used as `if` condition reports E1137 at the condition expression.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) {\n    if val {\n        print(1);\n    }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "val",
        },
        // Concrete non-generic inner function called with wrong concrete type.
        BadCase {
            prelude: "fn take_int(n: Int) -> Int { n }\n",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    take_int(true)\n}\nfn main() {}",
            code: codes::E1101,
            line: 3,
            needle: "true",
        },
        // Undefined variable inside a template.
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> Int {\n    missing_name + 1\n}\nfn main() {}",
            code: codes::E1001,
            line: 2,
            needle: "missing_name",
        },
        // Bare `return;` in a template returning `T` (E1107 at `return`).
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> T {\n    return;\n}\nfn main() {}",
            code: codes::E1107,
            line: 2,
            needle: "return",
        },
        // `-> T` completing without any tail value (E1107 at function name).
        BadCase {
            prelude: "",
            src: "fn bad<T: Copy>(val: T) -> T {\n    let x = 1;\n}\nfn main() {}",
            code: codes::E1107,
            line: 1,
            needle: "bad",
        },
    ];

    for case in &cases {
        let full = format!("{}{}", case.prelude, case.src);
        let d = assert_err_at_token(&full, case.code, case.line, case.needle);
        if case.code == codes::E1107 {
            assert!(
                !d.message.contains("`Int`") && !d.help.contains("`Int`"),
                "E1107 in `-> T` must not name placeholder Int: message={} help={}",
                d.message,
                d.help
            );
        }
    }

    // Help/reason text for `-> T` names `T` explicitly, not `Int` or `()`.
    let d_ret = err_m2(
        "fn bad<T: Copy>(val: T, b: Bool) -> T {\n    if b { return; }\n    val\n}\nfn main() {}",
    );
    assert_eq!(d_ret.code, codes::E1107);
    assert!(d_ret.message.contains("`T`"), "{}", d_ret.message);
    assert!(d_ret.help.contains("`T`"), "{}", d_ret.help);

    let d_miss = err_m2("fn bad<T: Copy>(val: T) -> T {\n    let x = 1;\n}\nfn main() {}");
    assert!(d_miss.reason.contains("`T`"), "{}", d_miss.reason);
    assert!(d_miss.help.contains("`T`"), "{}", d_miss.help);

    // Same definition instantiated must fail with the SAME code (never
    // silently pass under `T = Int`).
    let instantiated = "fn bad<T: Copy>(val: T) -> Int { { val } }\nfn main() { print(bad(1)); }";
    let d_inst = err_m2(instantiated);
    assert_eq!(d_inst.code, codes::E1137, "{d_inst:?}");

    let inst_concrete_in_t = "fn bad<T: Copy>(val: T) -> T { 0 }\nfn main() { print(bad(1)); }";
    assert_eq!(err_m2(inst_concrete_in_t).code, codes::E1137);
}

// ---------------------------------------------------------------------------
// Suite 3: Instantiation consistency across supported `Copy` substitutions
// ---------------------------------------------------------------------------

#[test]
fn suite_instantiation_consistency_across_copy_types() {
    let prelude = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant Color { Red, Green }\n",
        "variant Tag { Mark(Int) }\n",
    );

    // Each template is (source, function name, arity, call argument transform).
    struct TmplSpec {
        src: &'static str,
        name: &'static str,
        arity: usize,
        returns_option_of_t: bool,
    }

    let templates = [
        TmplSpec {
            src: "fn id<T: Copy>(t: T) -> T { { t } }\n",
            name: "id",
            arity: 1,
            returns_option_of_t: false,
        },
        TmplSpec {
            src: "fn id<T: Copy>(t: T) -> T { if true { t } else { t } }\n",
            name: "id",
            arity: 1,
            returns_option_of_t: false,
        },
        TmplSpec {
            src: "fn id<T: Copy>(t: T) -> T { match Option::Some(t) { Option::Some(v) => { v }, Option::None => { t } } }\n",
            name: "id",
            arity: 1,
            returns_option_of_t: false,
        },
        TmplSpec {
            src: "fn id<T: Copy>(t: T) -> T { id2(id2(t)) }\nfn id2<U: Copy>(v: U) -> U { v }\n",
            name: "id",
            arity: 1,
            returns_option_of_t: false,
        },
        TmplSpec {
            src: "fn keep<T: Copy>(t: T) -> Option<T> { let mut y: Option<T> = Option::None; y = Option::Some(t); y = Option::None; y = Option::Some(t); y }\n",
            name: "keep",
            arity: 1,
            returns_option_of_t: true,
        },
        TmplSpec {
            src: "fn keep2<T: Copy>(t: T) -> Option<Option<T>> { let mut y: Option<Option<T>> = Option::None; y = Option::Some(Option::None); y = Option::Some(Option::Some(t)); y }\n",
            name: "keep2",
            arity: 1,
            returns_option_of_t: true,
        },
        TmplSpec {
            src: "fn first_of<T: Copy>(a: T, b: T) -> T { if true { a } else { b } }\n",
            name: "first_of",
            arity: 2,
            returns_option_of_t: false,
        },
        TmplSpec {
            src: "fn via_block<T: Copy>(t: T) -> T { let x: T = { let y: T = t; y }; x }\n",
            name: "via_block",
            arity: 1,
            returns_option_of_t: false,
        },
    ];

    let substitutions = [
        ("7", "8"),
        ("true", "false"),
        ("Point(x: 1, y: 2)", "Point(x: 3, y: 4)"),
        ("Color::Red", "Color::Green"),
        ("Tag::Mark(5)", "Tag::Mark(6)"),
        ("Option::Some(9)", "Option::Some(10)"),
        ("Option::Some(true)", "Option::Some(false)"),
        (
            "Option::Some(Point(x: 0, y: 0))",
            "Option::Some(Point(x: 2, y: 2))",
        ),
    ];

    for tmpl in &templates {
        // Definition must be legal on its own (uncalled).
        ok_m2(&format!("{prelude}{}fn main() {{}}\n", tmpl.src));

        for &(a1, a2) in &substitutions {
            let arg1 = if tmpl.name == "keep2" {
                format!("Option::Some({a1})")
            } else {
                a1.to_string()
            };
            let arg2 = if tmpl.name == "keep2" {
                format!("Option::Some({a2})")
            } else {
                a2.to_string()
            };

            let call_args = if tmpl.arity == 2 {
                format!("{arg1}, {arg2}")
            } else {
                arg1.clone()
            };
            let src = format!(
                "{prelude}{}fn main() {{\n    discard {}({call_args});\n}}\n",
                tmpl.src, tmpl.name
            );
            ok_m2(&src);

            // Nested call inside an outer generic template passing symbolic `T`.
            let outer = if tmpl.name == "keep2" {
                format!(
                    "fn outer<T: Copy>(u: T) -> Option<Option<T>> {{ {}(u) }}\n",
                    tmpl.name
                )
            } else if tmpl.returns_option_of_t {
                format!(
                    "fn outer<T: Copy>(u: T) -> Option<T> {{ {}(u) }}\n",
                    tmpl.name
                )
            } else if tmpl.arity == 2 {
                format!("fn outer<T: Copy>(u: T) -> T {{ {}(u, u) }}\n", tmpl.name)
            } else {
                format!("fn outer<T: Copy>(u: T) -> T {{ {}(u) }}\n", tmpl.name)
            };
            // Only outer T = Int needs arg1's inner type (keep2 wraps a1 in Option).
            let outer_src = format!(
                "{prelude}{}{outer}fn main() {{\n    discard outer({arg1});\n}}\n",
                tmpl.src
            );
            ok_m2(&outer_src);
        }
    }
}

// ---------------------------------------------------------------------------
// Never-argument differential tests (plain vs generic function arguments)
// ---------------------------------------------------------------------------

#[test]
fn never_argument_differential_plain_vs_generic_and_unit_controls() {
    let prelude = concat!(
        "fn first<T: Copy>(a: T, b: T) -> T { a }\n",
        "fn plain_first_int(a: Int, b: Int) -> Int { a }\n",
        "fn plain_first_bool(a: Bool, b: Bool) -> Bool { a }\n",
        "fn unit_fn() {}\n",
    );

    // Arguments that never complete normally (`TypeState::Never`): accepted by
    // BOTH plain concrete functions and generic `T` positions once `T` is
    // fixed elsewhere. Each uses `loop {}` (not `return`) so it is independent
    // of the enclosing function's return type.
    let never_args = [
        "{ loop {} }",
        "({ loop {} })",
        "{ { loop {} } }",
        "{ let x = 1; loop {} }",
        "if true { loop {} } else { loop {} }",
    ];

    for nargs in never_args {
        for pos in 0..2 {
            let (pa, pb) = if pos == 0 { (nargs, "5") } else { ("5", nargs) };
            let plain_int = format!(
                "{prelude}fn f() -> Int {{ plain_first_int({pa}, {pb}) }}\nfn main() {{ discard f(); }}\n"
            );
            ok_m2(&plain_int);

            let (ba, bb) = if pos == 0 {
                (nargs, "true")
            } else {
                ("true", nargs)
            };
            let plain_bool = format!(
                "{prelude}fn f() -> Bool {{ plain_first_bool({ba}, {bb}) }}\nfn main() {{ discard f(); }}\n"
            );
            ok_m2(&plain_bool);

            let g_int = format!(
                "{prelude}fn f() -> Int {{ first({pa}, {pb}) }}\nfn main() {{ discard f(); }}\n"
            );
            ok_m2(&g_int);

            let g_bool = format!(
                "{prelude}fn f() -> Bool {{ first({ba}, {bb}) }}\nfn main() {{ discard f(); }}\n"
            );
            ok_m2(&g_bool);
        }

        // Inside a generic template with `T` symbolic: passing a never-block to
        // `T` while `t` fixes `T` must pass for every `Copy` instantiation.
        let in_tmpl = format!(
            "{prelude}fn wrap<T: Copy>(t: T) -> T {{ first(t, {nargs}) }}\nfn main() {{ discard wrap(1); discard wrap(true); }}\n"
        );
        ok_m2(&in_tmpl);

        // Never block inside an `if` position: diverging `if` argument takes
        // the context type in both plain and generic calls.
        let div_if = format!(
            "{prelude}fn f() -> Int {{ first(if true {{ {nargs} }} else {{ 6 }}, 5) }}\nfn main() {{ discard f(); }}\n"
        );
        ok_m2(&div_if);
    }

    // Negative control 1: two Never arguments give NO concrete `T` to infer.
    // Never must NOT masquerade as `Int` to invent a substitution.
    let two_never = concat!(
        "fn first<T: Copy>(a: T, b: T) -> T { a }\n",
        "fn f() -> Int { first({ loop {} }, { loop {} }) }\n",
        "fn main() { discard f(); }\n",
    );
    assert_eq!(err_m2(two_never).code, codes::E1138);

    // Negative control 2: plain unit blocks and unit calls are Unit, NOT Never:
    // rejected by plain Int functions (E1105) AND by generic `T` positions
    // (`E1137` `Copy` bound rejects unit).
    let unit_args = ["{ unit_fn(); }", "unit_fn()", "{}"];
    for uarg in unit_args {
        let plain =
            format!("{prelude}fn f() -> Int {{ plain_first_int(1, {uarg}) }}\nfn main() {{}}\n");
        let dp = err_m2(&plain);
        assert_eq!(
            dp.code,
            codes::E1105,
            "plain unit argument {uarg} must be E1105, got {dp:?}"
        );

        let generic = format!("{prelude}fn f() -> Int {{ first(1, {uarg}) }}\nfn main() {{}}\n");
        assert_eq!(err_m2(&generic).code, codes::E1137, "uarg={uarg}");
    }

    // `?` propagation in a template returning `T` or `Option<U>` reports E1133
    // (non-Result enclosing function) at `?`, with the real written type name.
    let prop_prelude = concat!(
        "variant ErrT { Bad }\n",
        "fn get() -> Result<Int, ErrT> { Result::Ok(1) }\n",
    );
    let bad_q_plain = format!("{prop_prelude}fn plain_f() -> Bool {{ get()? }}\nfn main() {{}}\n");
    let bad_q_gen =
        format!("{prop_prelude}fn gen_f<T: Copy>(t: T) -> T {{ get()? }}\nfn main() {{}}\n");
    let dp = err_m2(&bad_q_plain);
    let dg = err_m2(&bad_q_gen);
    assert_eq!(dp.code, codes::E1133);
    assert_eq!(dg.code, codes::E1133);
    let plain_col = "fn plain_f() -> Bool { get()? }".find('?').unwrap() as u64 + 1;
    let gen_col = "fn gen_f<T: Copy>(t: T) -> T { get()? }".find('?').unwrap() as u64 + 1;
    assert_eq!((dp.location.line, dp.location.column), (3, plain_col));
    assert_eq!((dg.location.line, dg.location.column), (3, gen_col));
    assert!(dg.message.contains("`T`"), "{}", dg.message);
    assert!(!dg.message.contains("`()`"), "{}", dg.message);

    let bad_q_opt = format!(
        "{prop_prelude}fn gen_u<U: Copy>(u: U) -> Option<U> {{ get()? }}\nfn main() {{}}\n"
    );
    let d_opt = err_m2(&bad_q_opt);
    assert_eq!(d_opt.code, codes::E1133);
    assert!(d_opt.message.contains("`Option<U>`"), "{}", d_opt.message);
}

// ---------------------------------------------------------------------------
// Bridge return-type placeholder invariants (PR C)
// ---------------------------------------------------------------------------

#[test]
fn nested_return_inside_block_never_checks_against_bridge_int_placeholder() {
    struct BadCase {
        src: &'static str,
        code: &'static str,
        line: u64,
        needle: &'static str,
    }
    let cases = [
        BadCase {
            src: "fn bad<T: Copy>(t: T) -> T {\n    { return 1; }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "1",
        },
        BadCase {
            src: "fn bad<T: Copy>(t: T, b: Bool) -> T {\n    if b { return 1; }\n    t\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "1",
        },
        BadCase {
            src: "fn bad<T: Copy>(t: T) -> T {\n    loop { return 1; }\n}\nfn main() {}",
            code: codes::E1137,
            line: 2,
            needle: "1",
        },
        BadCase {
            src: "fn bad<T: Copy>(t: T) -> T {\n    {\n        {\n            return 0;\n        }\n    }\n}\nfn main() {}",
            code: codes::E1137,
            line: 4,
            needle: "0",
        },
        BadCase {
            src: "fn bad<T: Copy>(t: T) -> Bool {\n    { return 0; }\n}\nfn main() {}",
            code: codes::E1101,
            line: 2,
            needle: "0",
        },
        BadCase {
            src: "fn bad<T: Copy>(t: T) -> T {\n    { return; }\n}\nfn main() {}",
            code: codes::E1107,
            line: 2,
            needle: "return",
        },
        BadCase {
            src: "variant ErrT { Bad }\nfn get() -> Result<Int, ErrT> { Result::Ok(1) }\nfn bad<T: Copy>(t: T) -> T {\n    { let x = get()?; return t; }\n    t\n}\nfn main() {}",
            code: codes::E1133,
            line: 4,
            needle: "?",
        },
    ];

    for case in &cases {
        let d = assert_err_at_token(case.src, case.code, case.line, case.needle);
        if case.code == codes::E1107 || case.code == codes::E1133 {
            assert!(
                d.message.contains("`T`"),
                "diagnostic must name T, got: {}",
                d.message
            );
        }

        let inst_call = if case.src.contains("b: Bool") {
            "discard bad(1, true);"
        } else {
            "discard bad(1);"
        };
        let with_call = case
            .src
            .replace("fn main() {}", &format!("fn main() {{ {inst_call} }}"));
        assert_eq!(
            err_m2(&with_call).code,
            case.code,
            "instantiated bad definition must fail with same code:\n{with_call}"
        );
    }
}

#[test]
fn nested_return_in_symbolic_return_templates_accepts_valid_values() {
    ok_m2(concat!(
        "fn ok_opt<T: Copy>(t: T, b: Bool) -> Option<T> {\n",
        "    if b { { return Option::None; } }\n",
        "    { return Option::Some(t); }\n",
        "}\n",
        "fn ok_t<T: Copy>(t: T) -> T { { return t; } }\n",
        "fn ok_bare_after_never<T: Copy>(t: T, b: Bool) -> T {\n",
        "    if b { { loop {} } }\n",
        "    return t;\n",
        "}\n",
        "fn main() {\n",
        "    match ok_opt(1, true) { Option::Some(v) => { print(v); }, Option::None => { print(2); } }\n",
        "    match ok_opt(true, false) { Option::Some(v) => { print(v); }, Option::None => { print(0); } }\n",
        "    print(ok_t(42));\n",
        "    print(ok_bare_after_never(true, false));\n",
        "}\n",
    ));

    let bad_concrete =
        "fn bad<T: Copy>(t: T) -> Int {\n    { return true; }\n    0\n}\nfn main() {}";
    let d = err_m2(bad_concrete);
    assert_eq!(d.code, codes::E1101, "{d:?}");
    assert_eq!((d.location.line, d.location.column), (2, 14), "{d:?}");
}

// ---------------------------------------------------------------------------
// Placeholder return-type and local-binding leaks through PlainBridge (PR D)
// ---------------------------------------------------------------------------

#[test]
fn symbolic_local_variable_called_reports_e1007_without_fake_int_type() {
    // `x` has symbolic type `T` (or unknown type from unannotated `let`), so
    // calling `x()` must report `E1007` (variable cannot be called), never
    // `E1002` (unknown function), and never claim `x` has type `Int`.
    for decl in ["let x: T = t;", "let x = t;"] {
        for tail in [
            "let y = x(); y",
            "return x();",
            "x(); t",
            "let y: Int = x(); t",
        ] {
            let src = format!(
                "fn bad<T: Copy>(t: T) -> Int {{\n    {decl}\n    {tail}\n}}\nfn main() {{}}"
            );
            let d = err_m2(&src);
            assert_eq!(d.code, codes::E1007, "decl={decl} tail={tail}: {d:?}");
            assert_eq!(d.message, "variable `x` cannot be called", "{d:?}");
            assert!(
                !d.help.contains("`x` has type `Int`") && !d.help.contains("`x` has type `Bool`"),
                "symbolic local `x` must not be assigned a concrete type in help: {}",
                d.help
            );
            assert!(
                d.help.contains("`x`")
                    || d.help
                        == "remove this expression, or call a declared function instead; a variable cannot be called.",
                "help should tell how to fix the call on x, got: {}",
                d.help
            );
        }
    }

    // Plain vs template E1007 parity for a concrete `Int` local in several positions.
    let bodies = [
        "v()",
        "let r = v(); r",
        "return v();",
        "v() + 1",
        "{ v() }",
        "if v() { print(1); } 1",
    ];
    for b in bodies {
        let p_src = format!("fn plain(n: Int) -> Int {{ let v = 3; {b} }}\nfn main() {{}}");
        let g_src =
            format!("fn gen<T: Copy>(t: T, n: Int) -> Int {{ let v = 3; {b} }}\nfn main() {{}}");
        let dp = err_m2(&p_src);
        let dg = err_m2(&g_src);
        assert_eq!(dg.code, codes::E1007, "body={b} dg={dg:?}");
        assert_eq!(dg.code, dp.code, "body={b}");
        assert_eq!(dg.message, dp.message, "body={b}");
        assert_eq!(
            dg.help, dp.help,
            "body={b} (help must use real position context)"
        );
    }
}

#[test]
fn bridge_discard_and_let_help_do_not_use_placeholder_int_return_type() {
    // 1. `E1112` in a `-> T` template must NOT suggest `return it` from a
    // concrete literal `1;` (because `return 1;` fails with E1137 in `-> T`).
    // `one();` is an implicit-discard call statement in a `-> T` template: the
    // PlainBridge checks it via `Checker::discarded`, where placeholder `Int`
    // used to equal `found == Int` and inject a bogus `return it` suggestion.
    for ret_ty in ["T", "Option<T>"] {
        let src = format!(
            "fn one() -> Int {{ 1 }}\nfn bad<T: Copy>(t: T) -> {ret_ty} {{\n    one();\n    t\n}}\nfn main() {{}}"
        );
        let src = if ret_ty == "T" {
            src
        } else {
            src.replace("    t\n", "    Option::None\n")
        };
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1112, "ret_ty={ret_ty}: {d:?}");
        assert!(
            !d.help.contains("return it"),
            "-> {ret_ty} template discard of `one()` must not suggest returning a concrete Int: {}",
            d.help
        );
        assert!(d.help.contains("discard expr;"), "{}", d.help);
    }

    // 2. Annotated `let` initializer mismatch in a `-> T` template: `a` is
    // read by `if a` (a `Bool` read) and by `return a;` (symbolic return `T`,
    // which does NOT force `a` to be `Int`). If `PlainBridge` treats its
    // placeholder `Int` return type as concrete, `name_use_in` counts
    // `return a;` as an `Int` read too and emits the contradictory help
    // claiming the binding is used where BOTH `Int` and `Bool` are required.
    for decl_body in [
        "let a: Int = true; if a { print(1); } return a;",
        "let a: Int = true; if a { print(1); } a",
    ] {
        let src = format!("fn bad<T: Copy>(t: T) -> T {{\n    {decl_body}\n}}\nfn main() {{}}");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1101, "decl_body={decl_body}: {d:?}");
        assert!(
            !d.help.contains("both `Int` and `Bool`"),
            "return a in `-> T` must not count as an Int read (decl_body={decl_body}): {}",
            d.help
        );
        assert!(
            d.help.contains("Bool"),
            "help should still name the Bool requirement from `if a`: {}",
            d.help
        );
    }

    // 3. When the template return type IS concrete `Bool` and `a` is returned
    // from it, the bridge DOES know the return type and gives the full
    // position-matching help identical to a plain function.
    let p = "fn plain(n: Int) -> Bool { let a: Int = true; a }";
    let g = "fn gen<T: Copy>(t: T, n: Int) -> Bool { let a: Int = true; a }";
    let dp = err_m2(&format!("{p}\nfn main() {{}}"));
    let dg = err_m2(&format!("{g}\nfn main() {{}}"));
    assert_eq!(dg.code, codes::E1101);
    assert_eq!(dg.message, dp.message);
    assert_eq!(dg.help, dp.help);
}

#[test]
fn bridge_let_init_help_ignores_symbolic_local_writes() {
    // `b` is annotated `Bool` but initialized to `1`; later `b = t;` assigns a
    // symbolic `T` value and `if b` reads `b` as `Bool`. If the placeholder
    // `HType::Int` synced for `t` were counted as an `Int` write, help would
    // tell the user to also change the assigned value to a `Bool` (or change
    // the annotation to `Int`), which still fails once `t` is not `Bool`.
    let src = "fn bad<T: Copy>(t: T) -> Bool {\n    let mut b: Bool = 1;\n    b = t;\n    if b { print(1); }\n    b\n}\nfn main() {}";
    let d = err_m2(src);
    assert_eq!(d.code, codes::E1101, "{d:?}");
    assert!(
        !d.help.contains("change the assigned value")
            && !d.help.contains("both `Int` and `Bool`")
            && !d.help.contains("both `Bool` and `Int`"),
        "placeholder `Int` of symbolic `t` must not count as an `Int` write on `b`: {}",
        d.help
    );

    // Plain vs template parity: the only difference is `b = t;` (a symbolic
    // write that imposes no concrete `Int` requirement on `b`), so both helps
    // must agree verbatim.
    let plain = "fn plain() -> Bool {\n    let mut b: Bool = 1;\n    if b { print(1); }\n    b\n}\nfn main() {}";
    let dp = err_m2(plain);
    assert_eq!(dp.code, codes::E1101, "{dp:?}");
    assert_eq!(d.message, dp.message);
    assert_eq!(d.help, dp.help, "template help must match plain help");

    // Assignment from `t` into another concrete binding `x` must not count
    // as an `Int` write on `x` either.
    let src = "fn bad<T: Copy>(t: T) -> T {\n    let mut x: Int = true;\n    x = t;\n    if x == true { print(1); }\n    t\n}\nfn main() {}";
    let d = err_m2(src);
    assert_eq!(d.code, codes::E1101, "{d:?}");
    assert!(
        !d.help.contains("change the assigned value") && !d.help.contains("both `Int` and `Bool`"),
        "`x = t` must not count as a concrete Int write on `x`: {}",
        d.help
    );
}

#[test]
fn bridge_let_init_help_ignores_annotations_and_template_calls() {
    // `let u: T = t;` in template scope must not enter `Walk`'s scope with
    // `ast_type(T) == HType::Int`: otherwise `b = u;` records an `Int` write.
    let src = concat!(
        "fn bad<T: Copy>(t: T) -> Bool {\n",
        "    let mut b: Bool = 1;\n",
        "    let u: T = t;\n",
        "    b = u;\n",
        "    if b { print(1); }\n",
        "    b\n",
        "}\n",
        "fn main() {}"
    );
    let dt = err_m2(src);
    assert_eq!(dt.code, codes::E1101, "{dt:?}");
    let plain = "fn plain() -> Bool {\n    let mut b: Bool = 1;\n    if b { print(1); }\n    b\n}\nfn main() {}";
    let dp = err_m2(plain);
    assert_eq!(
        dt.help, dp.help,
        "local `let u: T` must not force Int on `b`"
    );

    // Passing `b` to a generic template parameter `U` (`consume(b)`) inside
    // the template body must not make `Walk::call_args` treat `b` as read in
    // an `Int` position via `ast_type(U)`.
    let src = concat!(
        "fn consume<U: Copy>(x: U) -> Int { 0 }\n",
        "fn bad<T: Copy>(t: T) -> Bool {\n",
        "    let b: Int = true;\n",
        "    consume(b);\n",
        "    if b { print(1); }\n",
        "    b\n",
        "}\n",
        "fn main() {}"
    );
    let dt = err_m2(src);
    assert_eq!(dt.code, codes::E1101, "{dt:?}");
    assert!(
        !dt.help.contains("both `Int` and `Bool`"),
        "call argument position for template type parameter `U` must be Free: {}",
        dt.help
    );
    let plain = "fn plain() -> Bool {\n    let b: Int = true;\n    if b { print(1); }\n    b\n}\nfn main() {}";
    let dp = err_m2(plain);
    assert_eq!(dt.help, dp.help, "template call arg must match plain help");
}

#[test]
fn bridge_valid_symbolic_assignments_and_concrete_locals_still_pass() {
    // Marking placeholder bindings' types unknown to diagnostic helpers must
    // not affect valid templates: synced names, `mutable` and `parameter`
    // flags still drive duplicate/shadowing/assignment rules, and concrete
    // bindings still type-check normally through the bridge.
    ok_m2(concat!(
        "fn n_ok() -> Bool { true }\n",
        "fn ok<T: Copy>(t: T, n: Int) -> T {\n",
        "    let mut m: Int = n;\n",
        "    m = 2;\n",
        "    if m > 1 { m = 3; }\n",
        "    { let u: T = t; u }\n",
        "}\n",
        "fn ok_bool<T: Copy>(t: T) -> Bool {\n",
        "    let mut b: Bool = true;\n",
        "    if n_ok() { b = false; }\n",
        "    b\n",
        "}\n",
        "fn main() { print(ok(1, 0)); print(ok_bool(true)); }\n"
    ));
}
