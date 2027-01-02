//! Regression tests for nested generic call checking cost.
//!
//! `recheck_concrete_inferred_args` used to re-walk the entire argument subtree
//! after inferring the callee type parameter, so nested calls such as
//! `id(id(id(id(1))))` were checked `2^depth` times. A real semantic walk
//! counter on the template expression checker verifies that depths 4, 8, 12
//! and 16 stay linear instead of exponential.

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

fn nested_id_program(depth: usize) -> String {
    let mut expr = "1".to_string();
    for _ in 0..depth {
        expr = format!("id({expr})");
    }
    format!(
        "fn id<U: Copy>(x: U) -> U {{ x }}\nfn f<T: Copy>(x: T) -> Int {{\n    {expr}\n}}\nfn main() {{}}\n"
    )
}

#[test]
fn nested_generic_calls_walk_linearly_with_depth() {
    use super::check::{generic_expr_visits, reset_generic_expr_visits};

    let mut counts = Vec::new();
    for depth in [4usize, 8, 12, 16] {
        let src = nested_id_program(depth);
        reset_generic_expr_visits();
        check_m2(&src).unwrap_or_else(|d| panic!("depth {depth} must be valid: {d:?}"));
        let visits = generic_expr_visits();
        counts.push((depth, visits));
    }
    let (_, v4) = counts[0];
    let (_, v8) = counts[1];
    let (_, v12) = counts[2];
    let (_, v16) = counts[3];
    assert!(
        v4 > 0,
        "semantic walk counter must observe template checking"
    );
    assert!(
        v16 < 400,
        "depth-16 nested id calls must stay linear, got {v16} visits: {counts:?}"
    );
    let d1 = (v8 - v4) as f64;
    let d2 = (v12 - v8) as f64;
    let d3 = (v16 - v12) as f64;
    assert!(
        d1 > 0.0 && d2 <= d1 * 2.5 + 8.0 && d3 <= d2 * 2.5 + 8.0,
        "marginal cost per nesting level must not double: v4={v4} v8={v8} v12={v12} v16={v16}"
    );
}

#[test]
fn nested_generic_calls_keep_diagnostics_after_recheck_skip() {
    let bad_inner = "fn id<U: Copy>(x: U) -> U { x }\nfn f<T: Copy>(x: T) -> Int {\n    id(id(id(id(true + 1))))\n}\nfn main() {}\n";
    let d = check_m2(bad_inner).expect_err("inner operator mismatch must still fail");
    assert_eq!(d.code, codes::E1104, "{d:?}");

    let mismatch = "fn id<U: Copy>(x: U) -> U { x }\nfn take<U: Copy>(a: U, b: U) -> U { a }\nfn f<T: Copy>(x: T) -> Int {\n    id(take(id(1), id(true)))\n}\nfn main() {}\n";
    let d = check_m2(mismatch).expect_err("conflicting inferred types must still fail");
    assert_eq!(d.code, codes::E1139, "{d:?}");

    let concrete_fit = "fn id<U: Copy>(x: U) -> U { x }\nfn pair<U: Copy>(o: Option<U>, d: U) -> Option<U> { o }\nfn f<T: Copy>(x: T) -> Int {\n    let p = id(pair(Option::Some(true), 1));\n    0\n}\nfn main() {}\n";
    let d = check_m2(concrete_fit).expect_err("concrete fit mismatch must still fail");
    assert_eq!(d.code, codes::E1139, "{d:?}");
}

fn nested_id_program_with_prelude(prelude: &str, leaf: &str, depth: usize) -> String {
    let mut expr = leaf.to_string();
    for _ in 0..depth {
        expr = format!("id({expr})");
    }
    format!("{prelude}fn f<T: Copy>(x: T) -> Int {{\n    {expr}\n}}\nfn main() {{}}\n")
}

#[test]
fn nested_generic_calls_with_nonliteral_leaves_stay_linear() {
    use super::check::{generic_expr_visits, reset_generic_expr_visits};

    let prelude = concat!(
        "fn id<U: Copy>(x: U) -> U { x }\n",
        "fn ordinary_function() -> Int { 1 }\n",
    );
    let leaves = [
        "1",
        "1 + 2",
        "-1",
        "{ 1 }",
        "if true { 1 } else { 2 }",
        "ordinary_function()",
        "{ let a = 1; a }",
        "((1 + 2))",
    ];
    for leaf in leaves {
        let mut counts = Vec::new();
        for depth in [4usize, 8, 12, 16] {
            let src = nested_id_program_with_prelude(prelude, leaf, depth);
            reset_generic_expr_visits();
            check_m2(&src)
                .unwrap_or_else(|d| panic!("leaf `{leaf}` depth {depth} must be valid: {d:?}"));
            counts.push((depth, generic_expr_visits()));
        }
        let (_, v4) = counts[0];
        let (_, v8) = counts[1];
        let (_, v12) = counts[2];
        let (_, v16) = counts[3];
        assert!(
            v4 > 0 && v16 < 400,
            "leaf `{leaf}` nested id must stay linear, got {counts:?}"
        );
        let d1 = (v8 - v4) as f64;
        let d2 = (v12 - v8) as f64;
        let d3 = (v16 - v12) as f64;
        assert!(
            d1 > 0.0 && d2 <= d1 * 2.5 + 8.0 && d3 <= d2 * 2.5 + 8.0,
            "leaf `{leaf}` marginal cost must not double: {counts:?}"
        );
    }
}

#[test]
fn fanout_generic_trees_scale_with_source_size_not_squared() {
    use super::check::{generic_expr_visits, reset_generic_expr_visits};

    let prelude = concat!(
        "fn id<U: Copy>(x: U) -> U { x }\n",
        "fn first<U: Copy>(a: U, b: U) -> U { a }\n",
    );
    // Each level doubles the number of source call nodes in the AST itself,
    // so a linear-in-AST checker grows by ~2x per depth, never ~4x.
    let mut counts = Vec::new();
    for depth in [3usize, 4, 5, 6, 7] {
        let mut expr = "1 + 2".to_string();
        for _ in 0..depth {
            expr = format!("first(id({expr}), id({expr}))");
        }
        let src =
            format!("{prelude}fn f<T: Copy>(x: T) -> Int {{\n    {expr}\n}}\nfn main() {{}}\n");
        reset_generic_expr_visits();
        check_m2(&src).unwrap_or_else(|d| panic!("fanout depth {depth} must be valid: {d:?}"));
        counts.push((depth, generic_expr_visits()));
    }
    for pair in counts.windows(2) {
        let (d0, v0) = pair[0];
        let (d1, v1) = pair[1];
        assert!(
            v1 <= v0 * 2 + 64,
            "fanout visits must track AST size (~2x per depth), got {pair:?} from {counts:?} (prev depth {d0} -> {d1})"
        );
    }
}
