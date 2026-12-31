//! Regression tests for review findings on generic precheck, symbolic types,
//! non-`T` argument inference, parameter shadowing and never-block flow.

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
            "expected M2 program to check, got {} at L{}:{}: {} | help={}",
            d.code, d.location.line, d.location.column, d.message, d.help
        );
    }
}

fn err_m2(source: &str) -> Diagnostic {
    check_m2(source).expect_err("expected M2 program to be rejected")
}

#[test]
fn p1_01_generic_return_bound_cannot_escape_through_blocks_if_or_match() {
    for body in [
        "{ x }",
        "{ { x } }",
        "if b { x } else { x }",
        "if b { { x } } else { if b { x } else { 0 } }",
        "match o { Option::Some(v) => { v }, Option::None => { x } }",
        "match o { Option::Some(v) => { { x } }, Option::None => { { { x } } } }",
        "{ if b { return x; } { x } }",
    ] {
        let src = format!(
            "fn bad<T: Copy>(x: T, b: Bool, o: Option<T>) -> Int {{ {body} }}\nfn main() {{}}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "body={body}: {d:?}");
    }

    // Also `-> T` returning a concrete Int through a nested block or branch
    // must fail E1137 even when instantiated with T = Int and when uncalled.
    for body in [
        "{ 0 }",
        "if b { 0 } else { 0 }",
        "{ if b { 0 } else { x } }",
    ] {
        let src = format!(
            "fn bad<T: Copy>(x: T, b: Bool) -> T {{ {body} }}\nfn main() {{ print(bad(1, true)); }}\n"
        );
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "body={body}: {d:?}");
    }

    // Legal symbolic returns through blocks, if, match and diverging branches still pass.
    for body in [
        "{ x }",
        "{ { x } }",
        "if b { x } else { x }",
        "if b { x } else { return x; }",
        "match o { Option::Some(v) => { v }, Option::None => { x } }",
        "if !expr_completes_never() { x } else { x }",
    ] {
        let body = body.replace("!expr_completes_never()", "b");
        let src = format!(
            "fn good<T: Copy>(x: T, b: Bool, o: Option<T>) -> T {{ {body} }}\nfn main() {{ print(good(1, true, Option::Some(2))); print(good(true, false, Option::None)); }}\n"
        );
        ok_m2(&src);
    }

    // Symbolic position with a concrete non-Int argument type in an inner generic call.
    ok_m2(concat!(
        "fn id<U: Copy>(v: U) -> U { v }\n",
        "fn wrap<U: Copy>(v: U) -> Option<U> { Option::Some(v) }\n",
        "fn f<T: Copy>(t: T) -> T { id(t) }\n",
        "fn g<T: Copy>(t: T) -> T { { id(t) } }\n",
        "fn h<T: Copy>(t: T, b: Bool) -> T { if b { id(t) } else { id(t) } }\n",
        "fn m<T: Copy>(t: T) -> Option<T> { wrap(t) }\n",
        "fn main() { print(f(true)); print(g(7)); print(h(true, false)); discard m(1); }\n",
    ));
}

#[test]
fn p1_02_generic_bridge_never_treats_bool_or_record_arguments_as_int() {
    ok_m2(concat!(
        "record Point { x: Int, y: Int }\n",
        "variant Color { Red, Green(Int) }\n",
        "fn id<U: Copy>(v: U) -> U { v }\n",
        "fn test<T: Copy>(x: T) -> Bool { id(true) }\n",
        "fn take_pt<T: Copy>(t: T, p: Point) -> Point { id(p) }\n",
        "fn take_col<T: Copy>(t: T) -> Color { id(Color::Red) }\n",
        "fn nested<T: Copy>(t: T) -> Bool { id(id(true)) }\n",
        "fn main() {\n",
        "    print(test(1));\n",
        "    let p = take_pt(true, Point(x: 1, y: 2));\n",
        "    print(p.x);\n",
        "    discard take_col(1);\n",
        "    print(nested(0));\n",
        "}\n",
    ));

    // Inner concrete type errors inside an `Int`-typed parameter of a template
    // still report their true inner error, and concrete mismatch to `Int` on a
    // non-`T` parameter position is still E1101.
    let src = "fn id<U: Copy>(v: U) -> U { v }\nfn take_int(n: Int) -> Int { n }\nfn f<T: Copy>(t: T) -> Int { take_int(true) }\nfn main() {}\n";
    assert_eq!(err_m2(src).code, codes::E1101);
}

#[test]
fn p1_03_if_condition_that_never_completes_stops_branch_reachability() {
    // Ordinary function: condition returns 7, so `let x` never completes and
    // no tail is needed even without `else`.
    ok_m2(concat!(
        "fn f() -> Int {\n",
        "    let x = if ({ return 7; }) { 1 } else { 2 };\n",
        "}\n",
        "fn g() -> Int {\n",
        "    if ({ return 9; }) { return 1; }\n",
        "    let z = 0;\n",
        "}\n",
        "fn h(b: Bool) -> Int {\n",
        "    if b { return 1; } else if ({ return 5; }) { return 6; }\n",
        "    let z = 0;\n",
        "}\n",
        "fn main() { print(f()); print(g()); print(h(true)); }\n",
    ));

    // An unreachable `break` inside a branch after a diverging condition must
    // not make a surrounding `loop` appear to exit normally.
    let src = concat!(
        "fn f() -> Int {\n",
        "    loop {\n",
        "        if ({ return 1; }) { print(1); } else { break; }\n",
        "    }\n",
        "}\n",
        "fn main() { print(f()); }\n",
    );
    ok_m2(src);

    // Reachable `break` after a normally-completing condition still propagates.
    let bad = concat!(
        "fn f(flag: Bool) -> Int {\n",
        "    loop {\n",
        "        if flag { print(1); } else { break; }\n",
        "    }\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    assert_eq!(err_m2(bad).code, codes::E1107);

    // Generic template with the same diverging condition also passes.
    ok_m2(concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    let x = if ({ return 7; }) { 1 } else { 2 };\n",
        "}\n",
        "fn main() { print(f(1)); }\n",
    ));
}

#[test]
fn p2_01_uncalled_generic_rejects_parameter_shadowing_and_duplicate_let() {
    for src in [
        "fn bad<T: Copy>(x: T) { let x = 1; }\nfn main() {}\n",
        "fn bad<T: Copy>(x: T) { let x = 1; }\nfn main() { bad(1); }\n",
        "fn bad<T: Copy>(x: T) { { let x = 2; } }\nfn main() {}\n",
        "fn bad<T: Copy>(x: Int, t: T) { let y: T = t; let x = 1; }\nfn main() {}\n",
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, codes::E1009, "{src}: {d:?}");
    }
    // Same-block duplicate `let` of a concrete local in a template is also E1009.
    let dup = "fn bad<T: Copy>(t: T) { let a = 1; let a = 2; }\nfn main() {}\n";
    assert_eq!(err_m2(dup).code, codes::E1009);
    // Shadowing an outer *local* (not a parameter) in an inner block remains legal.
    ok_m2(
        "fn ok<T: Copy>(t: T) -> Int { let a = 1; let b = { let a = true; if a { 2 } else { 3 } }; a + b }\nfn main() { print(ok(1)); }\n",
    );
}

#[test]
fn p2_02_option_none_assignment_uses_target_type_not_int_placeholder() {
    ok_m2(concat!(
        "fn clear<T: Copy>(x: Option<T>) -> Option<T> {\n",
        "    let mut y = x;\n",
        "    y = Option::None;\n",
        "    y\n",
        "}\n",
        "fn clear2<T: Copy>(x: Option<Option<T>>) -> Option<Option<T>> {\n",
        "    let mut y: Option<Option<T>> = x;\n",
        "    y = Option::None;\n",
        "    y = Option::Some(Option::None);\n",
        "    y\n",
        "}\n",
        "fn main() {\n",
        "    discard clear(Option::Some(1));\n",
        "    discard clear(Option::Some(true));\n",
        "    discard clear2(Option::Some(Option::Some(1)));\n",
        "}\n",
    ));
}

#[test]
fn option_none_annotation_and_nested_some_none_use_symbolic_element_type() {
    ok_m2(concat!(
        "fn f<T: Copy>(x: T) -> Option<T> {\n",
        "    let y: Option<T> = Option::None;\n",
        "    y\n",
        "}\n",
        "fn g<T: Copy>(x: Option<Option<T>>) -> Option<Option<T>> {\n",
        "    let y: Option<Option<T>> = Option::None;\n",
        "    if true { Option::Some(Option::None) } else { y }\n",
        "}\n",
        "fn main() { discard f(1); discard g(Option::Some(Option::Some(true))); }\n",
    ));

    let bad = concat!(
        "fn g<T: Copy>(x: T) -> Option<Option<T>> {\n",
        "    let y: Option<Option<T>> = Option::Some(1);\n",
        "    y\n",
        "}\n",
        "fn main() { discard g(1); }\n",
    );
    assert!(matches!(err_m2(bad).code, codes::E1137 | codes::E1101));
}

#[test]
fn else_if_condition_never_completes_does_not_report_e1107() {
    ok_m2(concat!(
        "fn f(b: Bool) -> Int {\n",
        "    if b { return 1; } else if ({ return 5; }) { return 2; }\n",
        "    let y = 1;\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    ));
    let bad = concat!(
        "fn f(b: Bool) -> Int {\n",
        "    let y = if b { 1 } else if ({ return 5; }) { 2 };\n",
        "    y\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    assert_eq!(err_m2(bad).code, codes::E1113);
}

#[test]
fn p2_03_never_block_argument_matches_plain_function_inference() {
    ok_m2(concat!(
        "fn first<T: Copy>(a: T, b: T) -> T { a }\n",
        "fn f() -> Int { first(1, { return 7; }) }\n",
        "fn g() -> Bool { first(true, { return false; }) }\n",
        "fn h() -> Int { first({ return 3; }, 4) }\n",
        "fn main() { print(f()); }\n",
    ));

    // Plain unit (completing block without tail or unit call) is still rejected.
    let bad = "fn first<T: Copy>(a: T, b: T) -> T { a }\nfn unit_fn() {}\nfn f() -> Int { first(1, { unit_fn(); }) }\nfn main() {}\n";
    assert_eq!(err_m2(bad).code, codes::E1137);
}

#[test]
fn cached_plain_bridge_scopes_reset_between_statements() {
    // First let inside a block introduces `local_tmp`; after the block ends,
    // `local_tmp` must NOT be visible in a later statement's bridge, and a
    // sibling block reusing the cached HashMaps must see only its own locals.
    ok_m2(concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    { let local_tmp = 1; discard local_tmp; }\n",
        "    let other = 2;\n",
        "    other\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    ));
    let bad = concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    { let local_tmp = 1; let _ = 0; }\n",
        "    local_tmp\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    )
    .replace("let _ = 0;", "");
    assert_eq!(err_m2(&bad).code, codes::E1001);

    // Inner `return` inside a block when outer return type is `T` is checked
    // symbolically (not against the placeholder Int return type).
    ok_m2(concat!(
        "fn id<U: Copy>(v: U) -> U { v }\n",
        "fn f<T: Copy>(t: T, b: Bool) -> T { id(if b { { return t; } } else { t }) }\n",
        "fn main() { print(f(true, false)); print(f(3, true)); }\n",
    ));
}

#[test]
fn large_generic_template_reuses_one_plain_bridge_without_rescanning() {
    use super::check::{plain_bridge_constructions, reset_plain_bridge_constructions};
    // 1,000 non-T `let` bindings in one template all delegate to `PlainBridge`.
    // With one cached bridge per template they must reuse a single `PlainBridge`
    // instance (constant construction count, no per-statement `body_summary`).
    let mut body = String::new();
    for i in 0..1000 {
        body.push_str(&format!("let v{i} = {i} + 1;\n"));
    }
    body.push_str("v0");
    let src =
        format!("fn big<T: Copy>(t: T) -> Int {{\n{body}\n}}\nfn main() {{ print(big(true)); }}\n");
    reset_plain_bridge_constructions();
    ok_m2(&src);
    let made = plain_bridge_constructions();
    assert!(
        made <= 2,
        "expected at most 1-2 PlainBridge constructions for 1000 bridge statements, built {made}"
    );
}

#[test]
fn incremental_bridge_scope_sync_is_linear_not_quadratic() {
    use super::check::{reset_synced_binding_insertions, synced_binding_insertions};

    // N concrete local `let` bindings in one template are all visible to
    // every subsequent bridge call. With incremental log-cursor syncing,
    // each binding is inserted into the bridge at most once (plus bridge
    // parameter seeding), so total insertions grow linearly with N rather
    // than quadratically (N * (N + 1) / 2).
    let run_for = |n: usize| -> usize {
        let mut body = String::new();
        for i in 0..n {
            // Every statement bridges against the growing env; using `i`
            // forces a real bridge `statement()` call each time.
            body.push_str(&format!("let v{i} = {i} + 1;\n"));
        }
        body.push_str("v0");
        let src = format!(
            "fn big<T: Copy>(t: T) -> Int {{\n{body}\n}}\nfn main() {{ print(big(true)); }}\n"
        );
        reset_synced_binding_insertions();
        ok_m2(&src);
        synced_binding_insertions()
    };

    let small = run_for(250);
    let large = run_for(1000);
    assert!(
        small <= 400 && large <= 1300,
        "bridge binding insertions must be O(N): small(250)={small}, large(1000)={large}"
    );
}

#[test]
fn incremental_bridge_scope_sync_preserves_nested_and_sibling_scopes() {
    // Persistent outer bindings must stay visible inside nested blocks and
    // must NOT see inner sibling-block bindings after returning to outer.
    ok_m2(concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    let outer_a = 10;\n",
        "    let mut m = 1;\n",
        "    m = outer_a + 1;\n",
        "    {\n",
        "        let inner_a = outer_a + m;\n",
        "        {\n",
        "            let deep = inner_a + outer_a;\n",
        "            discard deep;\n",
        "        }\n",
        "        discard inner_a;\n",
        "    }\n",
        "    {\n",
        "        let sibling = outer_a + 2;\n",
        "        discard sibling;\n",
        "    }\n",
        "    outer_a\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    ));

    // Inner block local must NOT leak to a later bridge statement outside
    // its block (undefined variable is still reported as E1001).
    let leak = concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    { let inner_only = 3; discard inner_only; }\n",
        "    let after = 1 + 2;\n",
        "    inner_only\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    assert_eq!(err_m2(leak).code, codes::E1001);

    // A shadowed outer local in an inner block must be restored once the
    // inner block exits (same innermost name, different frame identity).
    ok_m2(concat!(
        "fn f<T: Copy>(t: T) -> Int {\n",
        "    let x = 5;\n",
        "    {\n",
        "        let x = true;\n",
        "        if x { discard 1; }\n",
        "    }\n",
        "    let y = x + 1;\n",
        "    y\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    ));

    // Assigning to a T-typed target or reading a T-typed local inside a
    // block handed to the bridge is never allowed (no placeholder Int read
    // or assignment check).
    let bad_assign = concat!(
        "fn f<T: Copy>(t: T) -> T {\n",
        "    {\n",
        "        let mut u: T = t;\n",
        "        u = true;\n",
        "        u\n",
        "    }\n",
        "}\n",
        "fn main() { print(f(1)); }\n",
    );
    assert_eq!(err_m2(bad_assign).code, codes::E1137);
}
