//! Regression tests for `let` initializer `TypeState` complexity and
//! `Never` handling under explicit type annotations.
//!
//! Guards two bugs:
//! - `init_binding_type` used to call `expr_state` twice per unannotated
//!   initializer (once directly, once via `expr_type`), doubling work at
//!   every nested block `let` level (`2^depth` visits, including in plain
//!   functions and `main` when the file declares any template).
//! - Annotated `let` initializers fed their `init_t` through that `Int`
//!   `Never` fallback and compared it against `T`, rejecting valid
//!   `let y: T = { return x; };` with `E1137` instead of keeping `T`.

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

fn nested_let_program(depth: usize, generic_in_file: bool) -> String {
    let mut init = "1".to_string();
    for level in (0..depth).rev() {
        init = format!("{{\n        let v{level} = {init};\n        v{level}\n    }}");
    }
    let template = if generic_in_file {
        "fn id_t<T: Copy>(x: T) -> T { x }\n"
    } else {
        ""
    };
    format!("{template}fn main() {{\n    let root = {init};\n    print(root);\n}}\n")
}

#[test]
fn nested_unannotated_block_lets_do_not_reinfer_exponentially() {
    use super::check::{reset_type_state_visits, type_state_visits};

    // Purely non-generic files are checked directly by `Checker` and never
    // invoke `Specializer::expr_state` at all (0 visits is optimal).
    reset_type_state_visits();
    check_m2(&nested_let_program(16, false)).expect("plain nested let must be valid");
    assert_eq!(
        type_state_visits(),
        0,
        "plain non-generic file must not run expr_state"
    );

    // A non-generic `main` sharing a file with a template is rewritten by
    // `Specializer` and must also infer nested initializers in linear visits.
    let src8 = nested_let_program(8, true);
    let src16 = nested_let_program(16, true);
    let src32 = nested_let_program(32, true);
    reset_type_state_visits();
    check_m2(&src8).expect("depth-8 nested let must be valid");
    let v8 = type_state_visits();
    reset_type_state_visits();
    check_m2(&src16).expect("depth-16 nested let must be valid");
    let v16 = type_state_visits();
    reset_type_state_visits();
    check_m2(&src32).expect("depth-32 nested let must be valid");
    let v32 = type_state_visits();
    assert!(
        v8 > 0 && v16 < v8 * 3,
        "type_state visits must grow linearly with nesting depth, not quadratically or exponentially: v8={v8} v16={v16}"
    );
    assert!(
        v16 < 20_000,
        "depth-16 let should take far fewer than 20k type_state visits, got {v16}"
    );
    assert!(
        v16 >= v8 && v32 >= v16,
        "visits must be monotone: {v8} {v16} {v32}"
    );
    let delta1 = (v16 - v8) as f64;
    let delta2 = (v32 - v16) as f64;
    assert!(
        delta2 <= delta1 * 1.5 + 32.0,
        "marginal type_state cost per nesting level must stay constant (linear): v8={v8} v16={v16} v32={v32}"
    );
}

#[test]
fn never_completing_tail_still_rewrites_inner_generic_calls() {
    // A function body tail (or value block tail) whose `if`/`match` never
    // completes normally still has to rewrite every generic call inside that
    // unreachable tail into monomorphized instances before `Checker` runs.
    for src in [
        concat!(
            "fn first<T: Copy>(a: T, b: T) -> T { a }\n",
            "fn f() -> Int { first(1, { loop {} }) }\n",
            "fn g() -> Int { first({ loop {} }, 5) }\n",
            "fn main() { print(f()); }\n",
        ),
        concat!(
            "fn unbox2<N: Copy>(x: N, y: N) -> N { x }\n",
            "fn box2<M: Copy>(x: M) -> M { x }\n",
            "fn f(n: Int, b: Bool) -> Int {\n",
            "    if n > 0 { if b { return n; } else { return unbox2(box2(2), n); } } unbox2(box2(n), 3)\n",
            "}\n",
            "fn main() { print(f(1, true)); }\n",
        ),
    ] {
        check_m2(src).unwrap_or_else(|d| {
            panic!("never-completing tail with generic calls must check cleanly: {d:?}\n{src}")
        });
    }
}

#[test]
fn template_body_nested_lets_also_infer_linearly() {
    use super::check::{reset_type_state_visits, type_state_visits};

    let build = |depth: usize| -> String {
        let mut init = "t".to_string();
        for level in (0..depth).rev() {
            init =
                format!("{{\n            let v{level} = {init};\n            v{level}\n        }}");
        }
        format!(
            "fn f<T: Copy>(t: T) -> T {{\n    let root = {init};\n    root\n}}\nfn main() {{ print(f(3)); }}\n"
        )
    };
    let small = build(8);
    let large = build(16);
    reset_type_state_visits();
    check_m2(&small).expect("template depth-8 symbolic let chain must pass");
    let vs = type_state_visits();
    reset_type_state_visits();
    check_m2(&large).expect("template depth-16 symbolic let chain must pass");
    let vl = type_state_visits();
    assert!(
        vs > 0 && vl < vs * 3,
        "template let type inference must be linear in nesting depth: small={vs} large={vl}"
    );
    let xl = build(32);
    reset_type_state_visits();
    check_m2(&xl).expect("template depth-32 symbolic let chain must pass");
    let vx = type_state_visits();
    assert!(vl >= vs && vx >= vl, "monotone visits: {vs} {vl} {vx}");
    let d1 = (vl - vs) as f64;
    let d2 = (vx - vl) as f64;
    assert!(
        d2 <= d1 * 1.5 + 32.0,
        "template marginal type_state cost per level must stay constant: small={vs} large={vl} xl={vx}"
    );
}

#[test]
fn annotated_let_diverging_init_keeps_declared_type() {
    // The body does not complete normally because the `let` initializer itself
    // always returns from the function, so `main` also calls the function to
    // prove monomorphized instances accept the same annotated `let`.
    for (ty_name, init_expr, inst_call) in [
        ("T", "{ return x; }", "print(f(true));"),
        ("T", "{ return x; }", "print(f(7));"),
        (
            "Option<T>",
            "{ return Option::Some(x); }",
            "discard f(true);",
        ),
    ] {
        let src = format!(
            "fn f<T: Copy>(x: T) -> {ty_name} {{\n    let y: {ty_name} = {init_expr};\n    return y;\n}}\nfn main() {{\n    {inst_call}\n}}\n"
        );
        check_m2(&src).unwrap_or_else(|d| {
            panic!("annotated Never let must be accepted ({ty_name}, inst {inst_call}): {d:?}")
        });
    }

    let concrete = "fn f(x: Bool) -> Bool {\n    let y: Bool = {\n        return x;\n    };\n    return y;\n}\nfn main() {\n    print(f(true));\n}\n";
    check_m2(concrete).expect("annotated concrete Bool diverging let must pass");
}

#[test]
fn unannotated_let_diverging_init_still_uses_init_fallback_and_inner_errors() {
    let bad = "fn f<T: Copy>(x: T) -> T {\n    let a = { return x; };\n    if a { return x; }\n    x\n}\nfn main() {}\n";
    let tokens = lex_with_edition(bad, Edition::M2).expect("lex");
    let program = parse_with_edition(&tokens, Edition::M2).expect("parse");
    let d = super::check::check_with_edition(&program, Edition::M2)
        .expect_err("if on unannotated diverging-let Int binding must be rejected");
    assert_eq!(d.code, codes::E1102, "{d:?}");
}
