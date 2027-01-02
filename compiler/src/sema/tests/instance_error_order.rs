//! Diagnostic ordering for monomorphization (`ensure_instance`) failures.
//!
//! A template call whose arguments infer a non-`Copy` (or otherwise invalid)
//! substitution must defer its instance-bound error into the rewritten AST as
//! a deferred generic sentinel, so `Checker` reports unknown callees (`E1002`),
//! arity mismatches (`E1103`), and earlier source-position argument errors
//! before the inner instance failure, matching `docs/spec/diagnostics.md`.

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
    check_m2(source).expect_err("expected program to be rejected")
}

const PRELUDE: &str = concat!(
    "variant ParseError { Bad }\n",
    "fn read() -> Result<Int, ParseError> { Result::Ok(1) }\n",
    "fn id<T: Copy>(v: T) -> T { v }\n",
    "fn two_ints(a: Int, b: Int) -> Int { a }\n",
    "fn zero_args() -> Int { 1 }\n",
    "fn missing(arg: Int) -> Int { arg }\n",
);

fn wrap(body: &str) -> String {
    format!("{PRELUDE}fn probe() -> Int {{\n    {body}\n}}\nfn main() {{}}\n")
}

#[test]
fn outer_unknown_callee_and_arity_beat_inner_non_copy_instance_error() {
    // Unknown outer function (never declared anywhere in the file).
    let d = err_m2(&wrap("missing_fn(id(read()))"));
    assert_eq!(d.code, codes::E1002, "expected E1002 before E1137: {d:?}");
    assert!(
        !d.message.contains("__reef_defer"),
        "sentinel leaked: {d:?}"
    );

    // Nested unknown callee two levels out.
    let d = err_m2(&wrap("print(missing_fn(id(read())))"));
    assert_eq!(d.code, codes::E1002, "expected E1002 in print arg: {d:?}");

    // Outer callee has wrong argument count.
    let d = err_m2(&wrap("zero_args(id(read()))"));
    assert_eq!(d.code, codes::E1103, "expected E1103 before E1137: {d:?}");
}

#[test]
fn earlier_argument_errors_beat_later_inner_instance_error() {
    // Parameter 0 (`true` where `Int` expected) precedes parameter 1 (`id(read())`).
    let d = err_m2(&wrap("two_ints(true, id(read()))"));
    assert_ne!(
        d.code,
        codes::E1137,
        "later E1137 must not mask earlier arg: {d:?}"
    );

    // Reversed order: `id(read())` is now the earliest failing argument and must
    // report its own `E1137` at the inner `id` callee location.
    let d_left = err_m2(&wrap("two_ints(id(read()), true)"));
    assert_eq!(
        d_left.code,
        codes::E1137,
        "leftmost failure must win: {d_left:?}"
    );
    assert!(
        d_left.message.contains("Result<Int, ParseError>") && d_left.message.contains("Copy"),
        "unexpected message: {d_left:?}"
    );
}

#[test]
fn standalone_non_copy_instance_error_still_reports_e1137_in_place() {
    for body in [
        "discard id(read()); 1",
        "let a = id(read()); 1",
        "let a = two_ints(id(read()), 0); a",
    ] {
        let d = err_m2(&wrap(body));
        assert_eq!(
            d.code,
            codes::E1137,
            "standalone `{body}` must still be E1137: {d:?}"
        );
        assert!(
            !d.message.contains("__reef_defer"),
            "sentinel leaked: {d:?}"
        );
        // The diagnostic points at the inner `id` call in the source body, not `probe`.
        let body_src = wrap(body);
        let expected_col: u64 = (body_src
            .lines()
            .find_map(|l| l.find("id(read())"))
            .expect("source contains inner id call")
            + 1) as u64;
        assert_eq!(
            d.location.column, expected_col,
            "wrong location for `{body}`: {d:?}"
        );
    }
}
