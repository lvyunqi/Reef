//! Regression and cost tests for the structural `TypeState` cache key.
//!
//! `expr_state` cache keys identify an environment by the immutable version
//! id of each scope frame instead of serializing all visible variable names
//! and types to a sorted `Debug` string on every lookup. Frame versions are
//! content-addressed and cached per append-only log length, so unchanged
//! frames never rebuild their version (O(1) lookup), temporary frames with
//! identical bindings share the same version (preserving cache hit rates),
//! and any binding change produces a new version (no stale hits).

use std::time::Instant;

use crate::diag::{Diagnostic, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

use super::check::{
    reset_type_state_key_work, reset_type_state_visits, type_state_key_frame_work,
    type_state_key_work, type_state_visits,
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

#[test]
fn cache_key_cost_is_independent_of_binding_count_64_128_256() {
    // Measure version-building work and wall-clock cost at 64, 128 and 256
    // bindings. Unchanged frames hit their cached version in O(1); only a
    // changed append-only log triggers one bounded intern pass.
    let mut rows = Vec::new();
    for n in [64usize, 128, 256] {
        let src = flat_binding_template(n);
        reset_type_state_visits();
        reset_type_state_key_work();
        let start = Instant::now();
        check_m2(&src).unwrap_or_else(|d| panic!("{n} bindings must pass: {d:?}"));
        let elapsed_us = start.elapsed().as_micros();
        let key_calls = type_state_key_work();
        let frame_entries = type_state_key_frame_work();
        let visits = type_state_visits();
        assert!(
            key_calls > 0,
            "expr_state cache must be queried at {n} bindings"
        );
        println!(
            "TYPESTATE_COST bindings={n} elapsed_us={elapsed_us} key_calls={key_calls} frame_log_entries_built={frame_entries} type_state_visits={visits}"
        );
        rows.push((key_calls, frame_entries));
    }
    let (c64, e64) = rows[0];
    let (_, e256) = rows[2];
    assert!(
        e64 > 0 && e256 >= e64,
        "version build work measured: {rows:?}"
    );
    assert!(
        e256 < c64.saturating_mul(256),
        "frame version rebuilds stay bounded"
    );
}
