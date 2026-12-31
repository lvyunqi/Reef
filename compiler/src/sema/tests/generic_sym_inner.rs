//! Probe differential parity for concrete non-`T` subexpressions nested
//! inside `T`-dependent positions (where `PlainBridge` cannot delegate the
//! whole expression and the symbolic precheck walker runs), plus an
//! expanded suite of legal `T: Copy` templates that must never be rejected
//! at definition time.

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

#[test]
fn legal_symbolic_templates_pass_at_definition_and_instantiation() {
    let cases: &[(&str, &str)] = &[
        // (function declaration, main body calling it with Int and Bool)
        (
            "fn f<T: Copy>(t: T) -> Option<T> { Option::Some(t) }",
            "match f(1) { Option::Some(v) => { print(v); }, Option::None => {} } match f(true) { Option::Some(v) => { print(v); }, Option::None => {} }",
        ),
        (
            "fn f<T: Copy>(t: T) -> Option<T> { if true { Option::Some(t) } else { Option::None } }",
            "match f(1) { Option::Some(v) => { print(v); }, Option::None => {} }",
        ),
        (
            "fn f<T: Copy>(t: T) -> Option<T> { let o = Option::Some(t); o }",
            "match f(1) { Option::Some(v) => { print(v); }, Option::None => {} }",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { let mut u: T = t; u = t; u }",
            "print(f(1)); print(f(true));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { { let t2: T = t; } let u = t; u }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { if true { return t; } t }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { while false { return t; } t }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { loop { break; } t }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T, o: Option<T>) -> T { match o { Option::Some(v) => { return v; }, Option::None => { t } } }",
            "print(f(1, Option::Some(2))); print(f(true, Option::None));",
        ),
        (
            "fn f<T: Copy>(t: T, o: Option<T>) -> Option<T> { match o { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::None } } }",
            "match f(1, Option::None) { Option::Some(v) => { print(v); }, Option::None => { print(0); } }",
        ),
        (
            "fn id<U: Copy>(v: U) -> U { v } fn f<T: Copy>(t: T) -> T { id(t) }",
            "print(f(1)); print(f(true));",
        ),
        (
            "fn id<U: Copy>(v: U) -> U { v } fn f<T: Copy>(t: T) -> Option<T> { Option::Some(id(t)) }",
            "match f(1) { Option::Some(v) => { print(v); }, Option::None => {} }",
        ),
        (
            "fn id<U: Copy>(v: U) -> U { v } fn f<T: Copy>(t: T) -> T { id(id(t)) }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { let a = 1; let _b = a; { let a = true; print(a); } t }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { let t2 = t; let t3 = t2; t3 }",
            "print(f(1)); print(f(false));",
        ),
        (
            "fn f<T: Copy>(t: T) -> Bool { let b = true; if b { true } else { false } }",
            "print(f(1)); print(f(true));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { let x: Int = 5; { let y: Int = x + 1; print(y); } t }",
            "print(f(1));",
        ),
        (
            "fn f<T: Copy>(t: T) -> T { let o = Option::Some(t); match o { Option::Some(v) => { v }, Option::None => { t } } }",
            "print(f(1));",
        ),
    ];

    let mut failures = Vec::new();
    for (idx, (decl, main_body)) in cases.iter().enumerate() {
        // Uncalled definition must pass
        let uncalled = format!("{decl}\nfn main() {{}}\n");
        if let Err(d) = check_m2(&uncalled) {
            failures.push(format!(
                "#{idx} UNCALLED rejected: {} {} at L{}:{} help={} | decl={decl}",
                d.code, d.message, d.location.line, d.location.column, d.help
            ));
        }
        // Instantiated definition must pass both definition and instantiation
        let called = format!("{decl}\nfn main() {{ {main_body} }}\n");
        if let Err(d) = check_m2(&called) {
            failures.push(format!(
                "#{idx} CALLED rejected: {} {} at L{}:{} help={} | src={called}",
                d.code, d.message, d.location.line, d.location.column, d.help
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "LEGAL FAILURES ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn concrete_inner_errors_near_symbolic_values_report_matching_codes() {
    // For each pair (template body using `t`, plain body replacing `t` with a
    // concrete `Int` variable `tv: Int`), when the error is a concrete
    // non-`T` mistake that does NOT depend on `t`'s substituted type, the
    // reported diagnostic code (and location line/column relative to the
    // function signature start) should match.
    struct Case {
        tag: &'static str,
        tmpl_sig: &'static str,
        tmpl_body: &'static str,
        plain_body: &'static str,
        expect_code: &'static str,
    }
    let cases = [
        Case {
            tag: "unknown_call_in_t_let",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let u: T = mystery(); u",
            plain_body: "let u: Int = mystery(); u",
            expect_code: codes::E1002,
        },
        Case {
            tag: "unknown_var_in_t_arg",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let u: T = id_g(missing_var); u",
            plain_body: "let u: Int = id_g(missing_var); u",
            expect_code: codes::E1001,
        },
        Case {
            tag: "concrete_addition_inside_t_let",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let u: T = true + 1; u",
            plain_body: "let u: Int = true + 1; u",
            expect_code: codes::E1104,
        },
        Case {
            tag: "concrete_bad_let_inside_block_returning_t",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "{ let a: Int = true; } t",
            plain_body: "{ let a: Int = true; } tv",
            expect_code: codes::E1101,
        },
        Case {
            tag: "concrete_bad_assign_before_symbolic_tail",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let mut n: Int = 0; n = false; t",
            plain_body: "let mut n: Int = 0; n = false; tv",
            expect_code: codes::E1101,
        },
        Case {
            tag: "undefined_var_in_if_cond_before_t_tail",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "if missing_cond { print(1); } t",
            plain_body: "if missing_cond { print(1); } tv",
            expect_code: codes::E1001,
        },
        Case {
            tag: "print_unit_inside_symbolic_fn",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "print(u()); t",
            plain_body: "print(u()); tv",
            expect_code: codes::E1105,
        },
        Case {
            tag: "return_wrong_concrete_from_int_fn_with_t_unused",
            tmpl_sig: "fn f<T: Copy>(t: T) -> Int",
            tmpl_body: "return t; 0",
            plain_body: "return tv; 0",
            expect_code: codes::E1137,
        },
        Case {
            tag: "duplicate_let_same_name_symbolic",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let u: T = t; let u: T = t; u",
            plain_body: "let u: Int = tv; let u: Int = tv; u",
            expect_code: codes::E1009,
        },
        Case {
            tag: "shadow_param_symbolic",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let t: T = t; t",
            plain_body: "let tv: Int = tv; tv",
            expect_code: codes::E1009,
        },
        Case {
            tag: "unknown_type_annotation",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "let u: UnknownRec = t; u",
            plain_body: "let u: UnknownRec = tv; u",
            expect_code: codes::E1011,
        },
        Case {
            tag: "call_plain_fn_wrong_arity_with_t_elsewhere",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "take_int(1, 2); t",
            plain_body: "take_int(1, 2); tv",
            expect_code: codes::E1103,
        },
        Case {
            tag: "call_plain_fn_wrong_arg_type_with_t_elsewhere",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "take_int(true); t",
            plain_body: "take_int(true); tv",
            expect_code: codes::E1101,
        },
        Case {
            tag: "call_plain_fn_with_t_arg_to_int_param",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "take_int(t); t",
            plain_body: "take_int(tv); tv",
            expect_code: codes::E1137,
        },
        Case {
            tag: "bare_return_in_t_returning_fn",
            tmpl_sig: "fn f<T: Copy>(t: T) -> T",
            tmpl_body: "return; t",
            plain_body: "return; tv",
            expect_code: codes::E1107,
        },
        Case {
            tag: "match_non_exhaustive_option_of_int_in_sym_fn",
            tmpl_sig: "fn f<T: Copy>(t: T, oi: Option<Int>) -> T",
            tmpl_body: "match oi { Option::Some(v) => { print(v); } } t",
            plain_body: "match oi { Option::Some(v) => { print(v); } } tv",
            expect_code: codes::E1124,
        },
    ];

    let prelude =
        "fn u() {}\nfn take_int(x: Int) -> Int { x }\nfn id_g<U: Copy>(v: U) -> U { v }\n";
    let mut mismatches = Vec::new();
    for c in cases {
        let ts = format!(
            "{prelude}{} {{ {} }}\nfn main() {{}}\n",
            c.tmpl_sig, c.tmpl_body
        );
        let ret_ty = c.tmpl_sig.split("-> ").nth(1).unwrap_or("");
        // Replace only a bare `T` return type with `Int` in the plain function
        // signature so the plain function itself never fails with E1011 on
        // `unknown type T` in its signature before reaching its body.
        let plain_ret = if ret_ty.trim() == "T" { "Int" } else { ret_ty };
        let p_sig = format!("fn plain(tv: Int, oi: Option<Int>) -> {plain_ret}");
        let ps = format!("{prelude}{p_sig} {{ {} }}\nfn main() {{}}\n", c.plain_body);
        let dg = check_m2(&ts).err();
        let dp = check_m2(&ps).err();
        let got_g = dg.as_ref().map(|d| d.code);
        let got_p = dp.as_ref().map(|d| d.code);
        if got_g != Some(c.expect_code) {
            mismatches.push(format!(
                "TEMPLATE {} expected {} got {:?} at {:?} msg={:?} help={:?} | src={ts}",
                c.tag,
                c.expect_code,
                got_g,
                dg.as_ref().map(|d| (d.location.line, d.location.column)),
                dg.as_ref().map(|d| &d.message),
                dg.as_ref().map(|d| &d.help),
            ));
        }
        let t_dep_specific = matches!(
            c.tag,
            "return_wrong_concrete_from_int_fn_with_t_unused"
                | "call_plain_fn_with_t_arg_to_int_param"
        );
        if !t_dep_specific && got_p != got_g {
            mismatches.push(format!(
                "DIFF {}: plain={:?} ({:?}) vs gen={:?} ({:?}) | plain_help={:?} gen_help={:?}",
                c.tag,
                got_p,
                dp.as_ref().map(|d| &d.message),
                got_g,
                dg.as_ref().map(|d| &d.message),
                dp.as_ref().map(|d| &d.help),
                dg.as_ref().map(|d| &d.help),
            ));
        }
    }

    // Local `let` annotation validity must be checked on the annotation even
    // when `init` is symbolic `t` (never skipped into an `E1137` on `t`).
    for (ann, init_t, init_plain) in [
        ("UnknownRec", "t", "tv"),
        ("Option<UnknownRec>", "t", "tv"),
        ("Result", "t", "tv"),
        ("Result<Int, ParseError>", "t", "tv"),
    ] {
        let pre = "variant ParseError { InvalidDigit }\n";
        let ts = format!(
            "{pre}fn bad<T: Copy>(t: T) -> T {{\n    let u: {ann} = {init_t};\n    t\n}}\nfn main() {{}}\n"
        );
        let ps = format!(
            "{pre}fn plain(tv: Int) -> Int {{\n    let u: {ann} = {init_plain};\n    tv\n}}\nfn main() {{}}\n"
        );
        let dg = check_m2(&ts).err();
        let dp = check_m2(&ps).err();
        match (&dp, &dg) {
            (Some(p), Some(g)) => {
                if p.code != g.code || p.message != g.message || p.help != g.help {
                    mismatches.push(format!(
                        "ANNOTATION {ann}: plain=({} {} | {}) gen=({} {} | {})",
                        p.code, p.message, p.help, g.code, g.message, g.help
                    ));
                }
            }
            _ => {
                mismatches.push(format!("ANNOTATION {ann}: plain={dp:?} gen={dg:?}"));
            }
        }
    }

    // Symbolic `T` annotations that ARE valid shapes (`T`, `Option<T>`)
    // continue to pass even when initialized from `t` or `Option::Some(t)`.
    let ok_src = concat!(
        "fn ok<T: Copy>(t: T) -> T {\n",
        "    let a: T = t;\n",
        "    let b: Option<T> = Option::Some(a);\n",
        "    match b { Option::Some(v) => { v }, Option::None => { t } }\n",
        "}\n",
        "fn main() { print(ok(1)); print(ok(true)); }\n"
    );
    assert!(check_m2(ok_src).is_ok(), "valid T annotations must pass");

    assert!(
        mismatches.is_empty(),
        "SYMBOLIC INNER MISMATCHES:\n{}",
        mismatches.join("\n")
    );
}
