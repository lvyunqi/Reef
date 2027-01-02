//! Regression and cost tests for the structural `TypeState` cache key.
//!
//! `expr_state` cache keys identify an environment by the immutable version
//! id of each scope frame instead of serializing all visible variable names
//! and types to a sorted `Debug` string on every lookup. Frame versions are
//! maintained incrementally in a per-compilation prefix-chain interner shared
//! by the root `Env` and its derived scopes: reading a version is O(1), frames
//! built with identical append histories share the same version id, resident
//! version metadata grows linearly (O(n) nodes, never O(n²) prefix snapshots),
//! and dropping the last `Env` frees the whole table.

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

use super::check::{
    reset_type_state_key_work, reset_type_state_visits, reset_version_table_work,
    type_state_key_work, type_state_visits, version_table_nodes_created,
};

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

#[test]
fn structural_key_preserves_shadowing_and_rebinding_results() {
    let ok_cases = [
        concat!(
            "fn f<T: Copy>(t: T, b: Bool) -> Int {\n",
            "    let x = 1;\n",
            "    let y = { let x = true; if x { x_int() } else { 0 } };\n",
            "    y + x\n",
            "}\n",
            "fn x_int() -> Int { 2 }\n",
            "fn main() { discard f(1, true); discard f(true, false); }\n",
        ),
        concat!(
            "fn f<T: Copy>(t: T, b: Bool) -> T {\n",
            "    let v0 = t;\n",
            "    let v1 = v0;\n",
            "    let u = 5;\n",
            "    let v2 = { let u = 1; u + 1 };\n",
            "    let v3 = v1;\n",
            "    v3\n",
            "}\n",
            "fn main() { discard f(1, true); discard f(true, false); }\n",
        ),
        concat!(
            "fn f<T: Copy>(t: T, b: Bool) -> Option<T> {\n",
            "    if b { Option::None } else { Option::Some(t) }\n",
            "}\n",
            "fn main() { discard f(1, true); discard f(true, false); }\n",
        ),
    ];
    for src in ok_cases {
        check_m2(src).unwrap_or_else(|d| panic!("expected ok: {d:?}\n{src}"));
    }

    // A later binding in the same frame must invalidate cache entries that
    // depended on earlier names (no stale hit across inner-frame shadowing).
    let shadow_bad = concat!(
        "fn f<T: Copy>(t: T) -> Bool {\n",
        "    let a = 1;\n",
        "    let _u = a + 1;\n",
        "    let b = { let a = true; a + 1 };\n",
        "    let _ = b;\n",
        "    let a = true;\n",
        "    a\n",
        "}\n",
        "fn main() { discard f(1); }\n",
    );
    assert!(
        check_m2(shadow_bad).is_err(),
        "shadowed Bool must not add as Int"
    );

    let opt_vs_t = concat!(
        "fn f<T: Copy>(t: T, b: Bool) -> Option<T> {\n",
        "    if b { Option::None } else { t }\n",
        "}\n",
        "fn main() {}\n",
    );
    let d = check_m2(opt_vs_t).expect_err("Option::None vs T must still fail");
    assert_eq!(d.code, codes::E1137);
}

fn flat_binding_template(n: usize) -> String {
    let mut src = String::from("fn chain<T: Copy>(t: T) -> Int {\n    let v0 = 1;\n");
    for i in 1..n {
        if i % 4 == 0 {
            src.push_str(&format!("    let v{i} = v{} + 1;\n", i - 1));
        } else {
            src.push_str(&format!("    let v{i} = v{};\n", i - 1));
        }
    }
    src.push_str(&format!(
        "    v{}\n}}\nfn main() {{ discard chain(1); }}\n",
        n - 1
    ));
    src
}

fn symbolic_binding_template(n: usize) -> String {
    // Symbolic `let v = t` chains referencing `T` bindings so every binding
    // stays symbolic and repeatedly triggers `expr_state` cache lookups.
    let mut src = String::from("fn chain<T: Copy>(t: T, b: Bool) -> T {\n    let v0 = t;\n");
    for i in 1..n {
        if i % 4 == 0 {
            src.push_str(&format!(
                "    let v{i} = if b {{ v{} }} else {{ t }};\n",
                i - 1
            ));
        } else if i % 4 == 1 {
            src.push_str(&format!("    let v{i} = {{ let u = v{}; u }};\n", i - 1));
        } else {
            src.push_str(&format!("    let v{i} = v{};\n", i - 1));
        }
    }
    src.push_str(&format!(
        "    v{}\n}}\nfn main() {{ discard chain(1, true); }}\n",
        n - 1
    ));
    src
}

#[test]
fn cache_key_cost_is_independent_of_binding_count_64_128_256() {
    for n in [64usize, 128, 256] {
        let src = flat_binding_template(n);
        reset_type_state_visits();
        reset_type_state_key_work();
        reset_version_table_work();
        check_m2(&src).unwrap_or_else(|d| panic!("{n} bindings must pass: {d:?}"));
        let key_calls = type_state_key_work();
        let nodes_created = version_table_nodes_created();
        assert!(
            key_calls > 0,
            "expr_state cache must be queried at {n} bindings"
        );
        assert!(
            nodes_created <= n * 2 + 32,
            "version nodes created at {n} bindings must stay O(n), got {nodes_created}"
        );
    }
}

#[test]
fn symbolic_binding_chain_version_storage_is_linear_and_table_is_per_compilation() {
    let mut node_counts = Vec::new();
    for n in [64usize, 128, 256, 512] {
        let src = symbolic_binding_template(n);
        reset_type_state_visits();
        reset_version_table_work();
        check_m2(&src).unwrap_or_else(|d| panic!("symbolic chain {n} must pass: {d:?}"));
        let nodes = version_table_nodes_created();
        assert!(
            type_state_visits() > n,
            "symbolic chain must exercise expr_state memoization"
        );
        node_counts.push((n, nodes));
    }
    for pair in node_counts.windows(2) {
        let (n0, nodes0) = pair[0];
        let (n1, nodes1) = pair[1];
        assert_eq!(n1, n0 * 2);
        assert!(
            nodes1 <= nodes0 * 2 + 64,
            "symbolic chain version nodes must grow linearly (O(n)), not quadratically: {node_counts:?}"
        );
    }

    // Across repeated independent compilations, resident per-compilation node
    // counts reset with each new root Env (never accumulating thread-locally).
    let src = symbolic_binding_template(256);
    let mut per_run = Vec::new();
    for _ in 0..8 {
        reset_version_table_work();
        check_m2(&src).expect("repeated compilation passes");
        per_run.push(version_table_nodes_created());
    }
    assert!(
        per_run.windows(2).all(|w| w[0] == w[1]),
        "each compilation must start from an empty version table: {per_run:?}"
    );
}
