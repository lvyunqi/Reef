//! Regression tests for deep `Paren`/`Block` chains in symbolic tail recovery.
//!
//! Previously `contextual_option_tail_type` and `tail_symbolic_type` gave up
//! after 32 levels and silently skipped the branch tail from agreement checks,
//! accepting programs with mismatched branch tails that the parser accepted.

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

fn on_driver_stack<F, T>(f: F) -> T
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    // Match the production compiler pipeline stack size (`driver.rs` uses 64 MiB)
    // because libtest's default 2 MiB thread stack cannot hold deep AST walks.
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn large-stack test worker")
        .join()
        .expect("large-stack test worker panicked")
}

fn wrap_parens(mut s: String, n: usize) -> String {
    for _ in 0..n {
        s = format!("({s})");
    }
    s
}

fn wrap_blocks(mut s: String, n: usize) -> String {
    for _ in 0..n {
        s = format!("{{ {s} }}");
    }
    s
}

#[test]
fn deep_paren_and_block_none_tails_recover_context_beyond_32_levels() {
    on_driver_stack(|| {
        for wrap_name in ["paren", "block"] {
            for n in [0usize, 1, 31, 32, 33, 40, 64, 100, 200] {
                let none_tail = match wrap_name {
                    "paren" => wrap_parens("Option::None".to_string(), n),
                    _ => wrap_blocks("Option::None".to_string(), n),
                };
                // Review case: `if b { <wrap(None)> } else { x }` in a function
                // returning `Option<T>`. Once `None` recovers `Option<T>`, the
                // branch join disagrees with the `else` tail `x: T` (`E1137`);
                // silently dropping the `None` tail left only `T` and accepted it.
                let bad_src = format!(
                    "fn f<T: Copy>(x: T, b: Bool) -> Option<T> {{\n    if b {{ {none_tail} }} else {{ x }}\n}}\nfn main() {{}}\n"
                );
                let d = check_m2(&bad_src).expect_err(&format!(
                    "{wrap_name} depth {n} must reject Option::None vs x: T branch mismatch"
                ));
                assert_eq!(
                    d.code,
                    codes::E1137,
                    "unexpected code at {wrap_name} depth {n}: {d:?}"
                );
                // The mismatch location is on the `else` tail `x`, invariant to
                // how deeply the `then` tail `None` was wrapped.
                let expected_col: u64 =
                    bad_src.lines().nth(1).unwrap().rfind('x').unwrap() as u64 + 1;
                assert_eq!(
                    d.location.column, expected_col,
                    "{wrap_name} depth {n}: {d:?}"
                );
            }
        }
    });
}

#[test]
fn deep_paren_and_block_symbolic_tails_match_concrete_expected_types() {
    on_driver_stack(|| {
        for wrap_name in ["paren", "block"] {
            for n in [0usize, 32, 33, 64, 128] {
                // `tail_symbolic_type` path: an expected concrete branch type with
                // a `T`-typed tail nested under deep Paren/Block wrappers.
                let t_tail = match wrap_name {
                    "paren" => wrap_parens("x".to_string(), n),
                    _ => wrap_blocks("x".to_string(), n),
                };
                let src = format!(
                    "fn f<T: Copy>(x: T, b: Bool) -> Int {{\n    if b {{ 1 }} else {{ {t_tail} }}\n}}\nfn main() {{}}\n"
                );
                let d = check_m2(&src).expect_err(&format!(
                    "tail_symbolic_type must reject T tail at {wrap_name} depth {n}"
                ));
                assert_eq!(d.code, codes::E1137, "{wrap_name} depth {n}: {d:?}");
            }
        }
    });
}

#[test]
fn deep_valid_none_tails_still_pass_beyond_32_levels() {
    on_driver_stack(|| {
        for wrap_name in ["paren", "block"] {
            for n in [32usize, 33, 64, 128] {
                let none_tail = match wrap_name {
                    "paren" => wrap_parens("Option::None".to_string(), n),
                    _ => wrap_blocks("Option::None".to_string(), n),
                };
                let ok_src = format!(
                    "fn f<T: Copy>(x: T, b: Bool) -> Option<T> {{\n    if b {{ {none_tail} }} else {{ Option::Some(x) }}\n}}\nfn main() {{}}\n"
                );
                check_m2(&ok_src).unwrap_or_else(|d| {
                    panic!("valid deep {wrap_name} depth {n} None branch must pass: {d:?}")
                });
            }
        }
    });
}
