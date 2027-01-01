//! Regression tests for reporting source-level template name uses and
//! internal-looking `__mono_` callees through the ordinary `Checker` after
//! monomorphization instead of an upfront syntax pre-scan. Covers source-order
//! precedence, real position `Context` / `parenthesised` help, and instance-name
//! collision avoidance.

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
                format!("replace:{}:{}", &source[*start..*end], text)
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

fn assert_identical_diagnostic(source_a: &str, da: &Diagnostic, source_b: &str, db: &Diagnostic) {
    assert_eq!(da.code, db.code, "code mismatch: {da:?} vs {db:?}");
    assert_eq!(
        da.location, db.location,
        "location mismatch: {da:?} vs {db:?}"
    );
    assert_eq!(da.message, db.message, "message mismatch");
    assert_eq!(da.reason, db.reason, "reason mismatch");
    assert_eq!(da.help, db.help, "help mismatch");
    assert_eq!(
        repair_texts(source_a, da),
        repair_texts(source_b, db),
        "repair mismatch"
    );
}

const GEN_DECLS: &str = "fn id_g<U: Copy>(u: U) -> U { u }\nfn ret_u<U: Copy>(u: U) -> Option<Int> { Option::Some(1) }\nfn id_int(p: Int) -> Int { p }\nfn main_probe_helper() {}\n";
const PLAIN_DECLS: &str = "fn id_g(u: Int) -> Int { u }\nfn ret_u(u: Int) -> Option<Int> { Option::Some(1) }\nfn id_int(p: Int) -> Int { p }\nfn main_probe_helper() {}\n";

fn wrap_main(decls: &str, body: &str) -> String {
    format!("{decls}fn main() {{\n{body}\n}}\n")
}

#[test]
fn bare_template_value_uses_match_plain_function_in_every_context() {
    // Non-symbolic return (`-> Option<Int>`): every position must match a plain
    // function of the same name and return type byte-for-byte.
    let ret_u_positions = [
        "    let x = ret_u;",
        "    let x: Int = ret_u;",
        "    let x: Bool = ret_u;",
        "    let mut x = 0; x = ret_u;",
        "    let mut x = false; x = ret_u;",
        "    if ret_u { print(1); }",
        "    while ret_u { break; }",
        "    let b = id_int(ret_u);",
        "    discard ret_u;",
        "    { ret_u }",
        "    return ret_u;",
        "    return (ret_u);",
        "    let y = (ret_u);",
    ];
    for body in ret_u_positions {
        let src_gen = wrap_main(GEN_DECLS, body);
        let src_plain = wrap_main(PLAIN_DECLS, body);
        let dg = check_m2(&src_gen).expect_err("bare template name must fail");
        let dp = check_m2(&src_plain).expect_err("bare plain function name must fail");
        assert_identical_diagnostic(&src_gen, &dg, &src_plain, &dp);
    }

    // `-> U` template returns a symbolic type parameter: still E1008 (never
    // E1001), and position/parenthesis facts reach the diagnostic builder.
    let id_positions = [
        "    let x = id_g;",
        "    let x: Int = id_g;",
        "    if id_g { print(1); }",
        "    discard id_g;",
        "    return id_g;",
        "    return (id_g);",
        "    let y = (id_g);",
    ];
    for body in id_positions {
        let src = wrap_main(GEN_DECLS, body);
        let d = check_m2(&src).expect_err("bare symbolic-return template must fail");
        assert_eq!(d.code, codes::E1008, "body={body}: {d:?}");
        assert_eq!(d.message, "function `id_g` cannot be used as a value");
    }
    let bare = check_m2(&wrap_main(GEN_DECLS, "    discard id_g;")).expect_err("must fail");
    let paren = check_m2(&wrap_main(GEN_DECLS, "    discard (id_g);")).expect_err("must fail");
    assert_ne!(bare.help, paren.help, "parenthesised flag must reach help");
    assert!(
        paren.help.contains("remove the parentheses around `id_g`"),
        "{}",
        paren.help
    );
}

#[test]
fn template_assignment_and_named_construction_match_rules_without_faking_zero() {
    for body in ["    id_g = 1;", "    ret_u = 1;", "    id_g = missing_rhs;"] {
        let src_gen = wrap_main(GEN_DECLS, body);
        let src_plain = wrap_main(PLAIN_DECLS, body);
        let dg = check_m2(&src_gen).expect_err("assignment to template must fail");
        let dp = check_m2(&src_plain).expect_err("assignment to function must fail");
        assert_identical_diagnostic(&src_gen, &dg, &src_plain, &dp);
        assert_eq!(dg.code, codes::E1008);
    }

    let dg = check_m2(&wrap_main(GEN_DECLS, "    id_g(x: 1);")).expect_err("named ctor must fail");
    assert_eq!(dg.code, codes::E1120, "{dg:?}");
    assert!(dg.help.contains("id_g(value)"), "{}", dg.help);
    assert!(
        !dg.help.contains("id_g(0)"),
        "must not fake Int sample: {}",
        dg.help
    );

    // Local bindings shadow template names (REQ-024).
    let shadow_let = wrap_main(GEN_DECLS, "    let id_g = 5;\n    print(id_g);");
    check_m2(&shadow_let).expect("local let shadowing template name must compile");

    let shadow_param_src = format!(
        "{GEN_DECLS}fn take_id(id_g: Int) -> Int {{ id_g }}\nfn main() {{ print(take_id(7)); }}\n"
    );
    check_m2(&shadow_param_src).expect("parameter shadowing template name must compile");
}

#[test]
fn later_template_or_mono_uses_never_preempt_earlier_source_errors() {
    let earlier = [
        ("    let a: Int = true;", codes::E1101),
        ("    let a = missing_xyz;", codes::E1001),
        ("    let a = missing_fn_abc();", codes::E1002),
        ("    print(1);\n    let a: Int = true;", codes::E1101),
    ];
    let later = [
        "    discard id_g;",
        "    let z = id_g;",
        "    id_g = 1;",
        "    id_g(x: 1);",
        "    discard ret_u;",
        "    let z = abc__mono_9();",
        "    abc__mono_9();",
        "    if abc__mono_9() { }",
    ];
    for (first, want_code) in earlier {
        for second in later {
            let body = format!("{first}\n{second}");
            let src_gen = wrap_main(GEN_DECLS, &body);
            let dg = check_m2(&src_gen).expect_err("must fail");
            assert_eq!(
                dg.code, want_code,
                "earlier error must win for body:\n{body}\ngot {dg:?}"
            );
            let solo_src = wrap_main(GEN_DECLS, first);
            let dsolo = check_m2(&solo_src).expect_err("first statement alone must fail");
            assert_identical_diagnostic(&src_gen, &dg, &solo_src, &dsolo);
        }
    }
}

#[test]
fn unknown_mono_looking_calls_match_unknown_callee_context_and_parity() {
    // Template `id` IS instantiated, yet unknown `__mono_` calls must get the
    // exact `E1002` help of an ordinary unknown callee in the same context.
    let positions = [
        "    let x: Int = ab__mono_1(1); print(x);",
        "    let x: Bool = ab__mono_1(1); print(0);",
        "    let x = ab__mono_1(1); print(x);",
        "    if ab__mono_1(1) { print(1); }",
        "    while ab__mono_1(1) { break; }",
        "    let y = ab__mono_1(1) + 2; print(y);",
    ];
    for body in positions {
        let src_mono = format!(
            "fn id<T: Copy>(x: T) -> T {{ x }}\nfn main() {{\n    print(id(3));\n{body}\n}}\n"
        );
        let src_ctrl = src_mono.replace("ab__mono_1", "ab_unknown_xx");
        let dm = check_m2(&src_mono).expect_err("__mono_ call must fail");
        let dc = check_m2(&src_ctrl).expect_err("unknown callee must fail");
        assert_eq!(dm.code, codes::E1002, "{body}: {dm:?}");
        assert_eq!(dm.location, dc.location, "location mismatch for {body}");
        assert_eq!(
            dm.message.replace("ab__mono_1", "<F>"),
            dc.message.replace("ab_unknown_xx", "<F>"),
            "message mismatch for {body}"
        );
        assert_eq!(dm.reason, dc.reason, "reason mismatch for {body}");
        assert_eq!(
            dm.help.replace("ab__mono_1", "<F>"),
            dc.help.replace("ab_unknown_xx", "<F>"),
            "help mismatch for {body}"
        );
    }
}

#[test]
fn mintable_instance_names_are_reserved_so_source_calls_never_bind_instances() {
    // Without reserving body identifiers in `used_names`, instantiating `id`
    // for `Int` would mint `id__mono_0`, making `id__mono_0(9)` accidentally
    // type-check and run the generated instance instead of failing E1002.
    for src in [
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id(1)); print(id__mono_0(9)); }\n",
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id__mono_0(9)); print(id(1)); }\n",
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id(1)); if id__mono_1(2) > 0 { print(3); } }\n",
    ] {
        let d = check_m2(src).expect_err("source call to __mono_ name must report E1002");
        assert_eq!(d.code, codes::E1002, "{src}: {d:?}");
        assert!(d.message.contains("__mono_"), "{src}: {d:?}");
        assert!(d.message.contains("unknown function"), "{src}: {d:?}");
    }

    // A local variable named `id__mono_0` is also avoided by instance naming
    // and remains a valid program.
    let ok_src = "fn id<T: Copy>(x: T) -> T { x }\nfn main() { let id__mono_0 = 5; print(id(1) + id__mono_0); }\n";
    check_m2(ok_src).expect("local variable with __mono_ name must still compile");
}
