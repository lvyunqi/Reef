//! Differential tests for template precheck call-resolution order,
//! symbolic-position help contexts, and non-`Int`/`Unit` placeholder handling
//! of `T`-returning template signatures (`E1103`, `E1008`, `E1007`, `E1001`).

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

fn ok_m2(source: &str) {
    if let Err(d) = check_m2(source) {
        panic!("expected program to check, got {d:?}\nsource:\n{source}");
    }
}

#[test]
fn arity_error_precedes_argument_inner_errors_like_plain_checker() {
    // Ordinary functions are checked by `Checker::check_call` (callee arity
    // before argument subexpressions). Template precheck must apply the same
    // callee-arity-first rule when a template calls a plain function.
    let plain_cases = [
        ("fn id(v: Int) -> Int { v }", "id(true, missing)"),
        ("fn id(v: Int) -> Int { v }", "(id(true, missing))"),
        ("fn id(a: Int, b: Bool) -> Int { a }", "id(missing)"),
    ];
    for (callee_decl, call_bad) in plain_cases {
        let p_src = format!(
            "{callee_decl}\nfn plain() -> Int {{ let bad: Int = {call_bad}; bad }}\nfn main() {{}}"
        );
        let g_src = format!(
            "{callee_decl}\nfn gen<T: Copy>(t: T) -> T {{ let bad: Int = {call_bad}; t }}\nfn main() {{}}"
        );
        let dp = err_m2(&p_src);
        let dg = err_m2(&g_src);
        assert_eq!(dp.code, codes::E1103, "p_src: {dp:?}");
        assert_eq!(dg.code, codes::E1103, "g_src ({call_bad}): {dg:?}");
        assert_eq!(dg.message, dp.message, "call_bad={call_bad}");
        assert_eq!(
            dg.help, dp.help,
            "call_bad={call_bad}: template calling plain fn E1103 help must match plain help"
        );
    }

    // Generic template callees checked inside template definitions also report
    // arity before argument subexpressions (`id(true, missing)` has 2 args
    // for 1 param, and `missing` must never turn it into `E1138` or `E1001`).
    let t_cases = [
        ("fn id<T: Copy>(v: T) -> T { v }", "id(true, missing)"),
        ("fn id<T: Copy>(v: T) -> T { v }", "(id(true, missing))"),
        (
            "fn id<T: Copy>(v: T) -> T { v }",
            "id(missing_name_extra, 2)",
        ),
    ];
    for (callee_decl, call_bad) in t_cases {
        let g_src = format!(
            "{callee_decl}\nfn gen<T: Copy>(t: T) -> T {{\n    let bad = {call_bad};\n    t\n}}\nfn main() {{}}"
        );
        let dg = err_m2(&g_src);
        assert_eq!(dg.code, codes::E1103, "call_bad={call_bad}: {dg:?}");
        assert!(
            !dg.help.contains("returns no value") && !dg.help.contains("returns `Int`"),
            "`-> T` template E1103 must not fake Int or Unit return: {}",
            dg.help
        );
        if call_bad.starts_with('(') {
            assert!(
                dg.help.contains("remove the parentheses around the call"),
                "parenthesised call help must mention removing parentheses: {}",
                dg.help
            );
        }
    }
}

#[test]
fn per_argument_order_checks_first_bad_argument_before_later_args() {
    // `take(Int, Bool)` given `(true, missing)` fails on argument 0's `E1101`
    // in a plain function; precheck used to walk ALL argument subexpressions
    // first and report argument 1's `missing` (`E1001`) instead.
    let prelude = "fn take(a: Int, b: Bool) -> Int { a }\n";
    let plain = format!("{prelude}fn plain() -> Int {{ take(true, missing) }}\nfn main() {{}}");
    let tmpl_missing_second = format!(
        "{prelude}fn gen<T: Copy>(t: T) -> Int {{ let a = take(true, missing); 0 }}\nfn main() {{}}"
    );

    let dp = err_m2(&plain);
    let dt = err_m2(&tmpl_missing_second);
    assert_eq!(
        dp.code,
        codes::E1101,
        "plain must reject arg0 Bool-as-Int: {dp:?}"
    );
    assert_eq!(
        dt.code, dp.code,
        "template must reject arg0 before arg1 missing: {dt:?}"
    );
    assert_eq!(dt.message, dp.message);
    assert_eq!(
        dt.help, dp.help,
        "arg0 context should match plain arg0 context"
    );

    // And when arg0 has an inner error (`missing0`) while arg1 also does
    // (`missing1`), the first undefined name in source order is reported.
    let plain2 =
        format!("{prelude}fn plain() -> Int {{ take(missing0, missing1) }}\nfn main() {{}}");
    let tmpl2 = format!(
        "{prelude}fn gen<T: Copy>(t: T) -> Int {{ let a = take(missing0, missing1); 0 }}\nfn main() {{}}"
    );
    let dp2 = err_m2(&plain2);
    let dt2 = err_m2(&tmpl2);
    assert_eq!(dp2.code, codes::E1001);
    assert_eq!(dt2.code, dp2.code);
    assert_eq!(dt2.message, dp2.message);
    assert_eq!(dt2.help, dp2.help);
}

#[test]
fn template_e1103_and_e1008_never_fabricate_int_or_unit_return() {
    // 1. `id<T>(v: T) -> T` called with 0 args in `let x: Int = id();`:
    // must NOT claim `id` returns `()` or fabricate an `Int` result.
    let e1103 = err_m2(concat!(
        "fn id<T: Copy>(v: T) -> T { v }\n",
        "fn bad<T: Copy>(t: T) -> T {\n",
        "    let x: Int = id();\n",
        "    t\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(e1103.code, codes::E1103, "{e1103:?}");
    assert!(
        e1103.help.contains("pass exactly 1 argument to `id`"),
        "{}",
        e1103.help
    );
    assert!(
        !e1103.help.contains("returns no value") && !e1103.help.contains("`Int` result"),
        "symbolic `-> T` return must not be described as unit or concrete Int: {}",
        e1103.help
    );

    // Arity on a concrete-return template still uses full ordinary E1103 help:
    let concrete_e1103 = err_m2(concat!(
        "fn zero<T: Copy>(v: T) -> Int { 0 }\n",
        "fn bad<T: Copy>(t: T) -> Bool {\n",
        "    if zero() { return true; }\n",
        "    false\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(concrete_e1103.code, codes::E1103, "{concrete_e1103:?}");
    assert!(
        concrete_e1103.help.contains("`Int`") && !concrete_e1103.help.contains("returns no value"),
        "concrete `-> Int` template arity help keeps its real Int return type: {}",
        concrete_e1103.help
    );

    // 2. Bare template name `id` (returns `T`) used as a value in `if id`:
    // must report E1008 without claiming `id` returns `()` or `Int`.
    let e1008 = err_m2(concat!(
        "fn id<T: Copy>(v: T) -> T { v }\n",
        "fn bad<T: Copy>(t: T) -> T {\n",
        "    if id { print(1); }\n",
        "    t\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(e1008.code, codes::E1008, "{e1008:?}");
    assert!(
        !e1008.help.contains("returns no value") && !e1008.help.contains("`Int`"),
        "symbolic-return template used as value must not be called unit or Int: {}",
        e1008.help
    );

    // A concrete-return template (`-> Bool`) used as a value gets the exact
    // ordinary E1008 help naming `Bool`.
    let plain_e1008 = err_m2(
        "fn flag() -> Bool { true }\nfn p() -> Bool { if flag { return true; } false }\nfn main() {}",
    );
    let tmpl_e1008 = err_m2(
        "fn flag<T: Copy>(x: T) -> Bool { true }\nfn g<T: Copy>(t: T) -> Bool { if flag { return true; } false }\nfn main() {}",
    );
    assert_eq!(plain_e1008.code, codes::E1008);
    assert_eq!(tmpl_e1008.code, codes::E1008);
    assert_eq!(tmpl_e1008.help, plain_e1008.help);
}

#[test]
fn symbolic_param_context_does_not_emit_result_only_help() {
    // a) Unknown function call in `let x: T = ...` (init context is SymbolicParam).
    let e1002 = err_m2(concat!(
        "fn bad<T: Copy>(t: T) -> T {\n",
        "    let x: T = mystery(1);\n",
        "    x\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(e1002.code, codes::E1002, "{e1002:?}");
    assert!(
        !e1002.help.contains("`Result`"),
        "SymbolicParam unknown callee help must not demand `Result`: {}",
        e1002.help
    );

    // b) Local variables called as functions in `T` positions: a concrete
    //    `Bool` local goes through `variable_called_as_function`, which used
    //    to share the `Result` help branch with `SymbolicParam`.
    for local_decl in [
        "let x: T = t; let y: T = x();",
        "let b: Bool = true; let y: T = b();",
    ] {
        let src =
            format!("fn bad<T: Copy>(t: T) -> T {{\n    {local_decl}\n    t\n}}\nfn main() {{}}");
        let e1007 = err_m2(&src);
        assert_eq!(e1007.code, codes::E1007, "{local_decl}: {e1007:?}");
        assert!(
            !e1007.help.contains("`Result`"),
            "SymbolicParam E1007 help must not mention `Result` ({local_decl}): {}",
            e1007.help
        );
    }

    // c) Bare function name `id` used in a `T`-typed let initializer.
    let e1008 = err_m2(concat!(
        "fn id<T: Copy>(v: T) -> T { v }\n",
        "fn bad<T: Copy>(t: T) -> T {\n",
        "    let y: T = id;\n",
        "    y\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(e1008.code, codes::E1008, "{e1008:?}");
    assert!(
        !e1008.help.contains("`Result`"),
        "SymbolicParam function-as-value help must not mention `Result`: {}",
        e1008.help
    );
}

#[test]
fn valid_nested_generic_calls_still_check_and_monomorphize() {
    ok_m2(concat!(
        "fn id<T: Copy>(v: T) -> T { v }\n",
        "fn outer<T: Copy>(t: T) -> T {\n",
        "    let a = id(t);\n",
        "    id(a)\n",
        "}\n",
        "fn main() {\n",
        "    print(outer(42));\n",
        "    print(outer(true));\n",
        "}\n"
    ));
}

#[test]
fn undefined_argument_in_template_call_reports_e1001_not_cannot_infer() {
    // `id(missing)` where `id<T: Copy>(x: T) -> T` cannot infer `T` from a type
    // but MUST report `E1001` for the undefined name, never `E1138`.
    let d = err_m2("fn id<T: Copy>(x: T) -> T { x }\nfn main() { print(id(missing_name)); }\n");
    assert_eq!(d.code, codes::E1001, "{d:?}");
    assert!(d.message.contains("missing_name"), "{d:?}");

    // Inside an uncalled template, undefined variable in a concrete parameter
    // position (`n: Int`) still names `Int` in its `let` hint from the position,
    // while inside a `T` parameter position (`id(missing)`) it never claims
    // the variable must be `Int` or `Bool`.
    let concrete = err_m2(concat!(
        "fn need(n: Int) -> Int { n }\n",
        "fn bad<T: Copy>(t: T) -> Int {\n",
        "    need(missing_int);\n",
        "    0\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(concrete.code, codes::E1001, "{concrete:?}");
    assert!(concrete.help.contains(": Int ="), "{concrete:?}");

    let symbolic = err_m2(concat!(
        "fn id<U: Copy>(v: U) -> U { v }\n",
        "fn bad<T: Copy>(t: T) -> T {\n",
        "    let r = id(missing_sym);\n",
        "    t\n",
        "}\n",
        "fn main() {}"
    ));
    assert_eq!(symbolic.code, codes::E1001, "{symbolic:?}");
    assert!(
        !symbolic.help.contains("`Int`") && !symbolic.help.contains("`Bool`"),
        "undefined variable passed to `T` parameter must not invent Int/Bool type: {}",
        symbolic.help
    );
}
