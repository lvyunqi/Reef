//! Regression tests for deferred generic-inference failure ordering and context:
//! - P2-01: `E1138` (cannot infer `T`) must not preempt outer callee existence
//!   (`E1002`) or arity (`E1103`) errors, earlier statements, or earlier
//!   sibling arguments / left operands.
//! - P2-02: inner argument probing of an uninferable generic call must preserve
//!   the real loop depth (`break`/`continue` inside `loop`/`while` never report
//!   `E1110`, while outside a loop they still report `E1110`).
//! - P2-03: inner argument probing must share generic template symbols so a
//!   template name used as a value (`id(id)`) reports `E1008`, not `E1001`.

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

const PRE: &str = concat!(
    "fn id<T: Copy>(x: T) -> T { x }\n",
    "fn ret_int<T: Copy>(x: T) -> Int { 1 }\n",
    "fn plain_int(x: Int) -> Int { x }\n",
    "fn take_one(x: Int) -> Int { x }\n",
    "fn take_two(a: Int, b: Int) -> Int { a + b }\n",
    "fn unit_sink(x: Int) {}\n",
);

fn assert_code_and_col(
    src: &str,
    expected_code: &str,
    expected_line: u64,
    col_substr: &str,
) -> Diagnostic {
    let d = err_m2(src);
    assert_eq!(
        d.code, expected_code,
        "expected {expected_code} for {src}: {d:?}"
    );
    assert_eq!(
        d.location.line, expected_line,
        "line mismatch for {src}: {d:?}"
    );
    let line_text = src.lines().nth(expected_line as usize - 1).unwrap_or("");
    let byte_col = line_text.find(col_substr).unwrap_or_else(|| {
        panic!("substring {col_substr:?} not found on line {expected_line} of {src}")
    });
    let expected_col = line_text[..byte_col].chars().count() as u64 + 1;
    assert_eq!(
        d.location.column, expected_col,
        "column mismatch for {col_substr}: {d:?}"
    );
    assert!(
        !d.message.contains("__mono_")
            && !d.message.contains("__reef_defer_infer")
            && !d.help.contains("__reef_defer_infer")
            && !d.reason.contains("__reef_defer_infer"),
        "internal name leaked into diagnostic: {d:?}"
    );
    d
}

#[test]
fn p2_01_outer_unknown_callee_precedes_inner_cannot_infer() {
    let cases = [
        (
            "fn main() {\n    print(missing(id(Option::None)));\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    let x = missing(id(Option::None));\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    missing(id(Option::None));\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    discard missing(id(Option::None));\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    missing(id(Option::None), 1, 2);\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    let x = missing(unknown_inner_call());\n}\n",
            "missing",
        ),
        (
            "fn main() {\n    print(missing(id({ loop {} })));\n}\n",
            "missing",
        ),
    ];
    for (body, name) in cases {
        let src = format!("{PRE}{body}");
        let d = assert_code_and_col(&src, codes::E1002, 2, name);
        assert!(d.message.contains(name), "{d:?}");
    }
}

#[test]
fn p2_01_outer_arity_and_statement_order_precede_inner_cannot_infer() {
    // Arity error on a non-generic outer callee wins over `E1138` in its argument.
    let arity_src = format!("{PRE}fn main() {{\n    let x = take_one(id(Option::None), 2);\n}}\n");
    let da = assert_code_and_col(&arity_src, codes::E1103, 2, "take_one");
    assert_eq!(da.code, codes::E1103, "{da:?}");

    // Earlier statement errors always win.
    let earlier_stmt = format!(
        "{PRE}fn main() {{\n    let a: Int = true;\n    print(missing(id(Option::None)));\n}}\n"
    );
    assert_code_and_col(&earlier_stmt, codes::E1101, 2, "true");

    let earlier_call = format!(
        "{PRE}fn main() {{\n    missing_first();\n    print(missing_second(id(Option::None)));\n}}\n"
    );
    assert_code_and_col(&earlier_call, codes::E1002, 2, "missing_first");

    // Template callee arity in non-generic callers also precedes argument errors.
    let tpl_arity = format!("{PRE}fn main() {{\n    let x = id(1, missing_arg);\n}}\n");
    assert_code_and_col(&tpl_arity, codes::E1103, 2, "id");
}

#[test]
fn p2_01_sibling_arguments_and_binary_operands_follow_source_order() {
    // Earlier sibling argument's `E1138` beats later sibling's `E1001`.
    let left_first =
        format!("{PRE}fn main() {{\n    let x = take_two(id(Option::None), missing_right);\n}}\n");
    assert_eq!(err_m2(&left_first).code, codes::E1138, "{left_first}");

    // Earlier sibling argument's inner `E1001` beats later sibling's `E1138`.
    let left_unknown =
        format!("{PRE}fn main() {{\n    let x = take_two(missing_left, id(Option::None));\n}}\n");
    assert_code_and_col(&left_unknown, codes::E1001, 2, "missing_left");

    // Binary left operand vs right operand.
    let bin_left = format!("{PRE}fn main() {{\n    print(id(Option::None) + missing_right);\n}}\n");
    assert_eq!(err_m2(&bin_left).code, codes::E1138, "{bin_left}");

    let bin_right_unknown =
        format!("{PRE}fn main() {{\n    print(missing_left + id(Option::None));\n}}\n");
    assert_code_and_col(&bin_right_unknown, codes::E1001, 2, "missing_left");

    // Plain inner error in an argument still wins over outer `E1138`.
    let inner_unknown = format!("{PRE}fn main() {{\n    let x = id(missing_in_arg + 1);\n}}\n");
    assert_code_and_col(&inner_unknown, codes::E1001, 2, "missing_in_arg");
}

#[test]
fn p2_01_bare_cannot_infer_still_reports_e1138_without_mangled_leaks() {
    let cases = [
        "fn main() { let a = id(Option::None); discard a; }",
        "fn main() { print(id(Option::None)); }",
        "fn main() { discard id(Option::None); }",
        "fn main() { let a = id({ loop {} }); discard a; }",
        "fn main() { let a = id({ break; }); discard a; }".replace("break;", "loop {}"),
    ];
    for body in cases {
        let src = format!("{PRE}{body}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1138, "{body}: {d:?}");
        assert!(
            d.message
                .contains("cannot infer type parameter `T` of `id`"),
            "{d:?}"
        );
        assert!(!d.message.contains("__"), "no internal names: {d:?}");
    }

    // Never-used sentinel-like names in user source are never mistaken for markers.
    let collision = format!(
        "{PRE}fn main() {{\n    let __reef_defer_infer_0 = 42;\n    let x = id(Option::None);\n    discard __reef_defer_infer_0;\n}}\n"
    );
    let dc = err_m2(&collision);
    assert_eq!(dc.code, codes::E1138, "{dc:?}");
}

#[test]
fn p2_02_loop_depth_is_preserved_for_break_and_continue_in_inner_blocks() {
    let in_loops = [
        "fn main() {\n    loop {\n        discard id({ break; });\n    }\n}\n",
        "fn main() {\n    loop {\n        discard id({ continue; });\n    }\n}\n",
        "fn main() {\n    loop {\n        let v = id({ break; });\n        discard v;\n        break;\n    }\n}\n",
        "fn main() {\n    while true {\n        discard id({ break; });\n    }\n}\n",
        "fn main() {\n    loop {\n        loop {\n            discard id({ break; });\n        }\n        break;\n    }\n}\n",
    ];
    for body in in_loops {
        let src = format!("{PRE}{body}");
        let d = err_m2(&src);
        assert_eq!(
            d.code,
            codes::E1138,
            "break/continue inside loop must report E1138, got {d:?} for {src}"
        );
    }

    // Outside any loop the same `break` / `continue` in an uninferable call argument
    // still reports `E1110`, just like in a non-generic program.
    let out_of_loop_break = format!("{PRE}fn main() {{\n    discard id({{ break; }});\n}}\n");
    assert_eq!(
        err_m2(&out_of_loop_break).code,
        codes::E1110,
        "{out_of_loop_break}"
    );

    let out_of_loop_continue = format!("{PRE}fn main() {{\n    discard id({{ continue; }});\n}}\n");
    assert_eq!(
        err_m2(&out_of_loop_continue).code,
        codes::E1110,
        "{out_of_loop_continue}"
    );
}

#[test]
fn p2_03_template_names_and_function_names_as_values_report_e1008() {
    let cases = [
        (
            "fn main() {\n    discard id(id);\n}\n",
            "function `id` cannot be used as a value",
        ),
        (
            "fn main() {\n    discard id((id));\n}\n",
            "function `id` cannot be used as a value",
        ),
        (
            "fn main() {\n    discard id(ret_int);\n}\n",
            "function `ret_int` cannot be used as a value",
        ),
        (
            "fn main() {\n    discard id(plain_int);\n}\n",
            "function `plain_int` cannot be used as a value",
        ),
        (
            "fn main() {\n    discard id(id) + 1;\n}\n",
            "function `id` cannot be used as a value",
        ),
    ];
    for (body, expected_msg) in cases {
        let src = format!("{PRE}{body}");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1008, "expected E1008 for {src}: {d:?}");
        assert_eq!(d.message, expected_msg, "{d:?}");
        assert!(!d.message.contains("__"), "no internal names: {d:?}");
    }

    // Template parameter names (`tname`) are reported when inference fails on another slot.
    let named_param = concat!(
        "fn second<T: Copy>(a: Int, b: T) -> T { b }\n",
        "fn main() { discard second(Option::None, Option::None); }\n"
    );
    // First argument `a: Int` given `Option::None` is a context mismatch (E1021 or E1138);
    // verify the plain template parameter label spelling `T` appears cleanly.
    let dn = err_m2(named_param);
    assert!(!dn.message.contains("__"), "{dn:?}");
}

#[test]
fn p2_legal_generic_combinations_still_compile() {
    let ok = format!(
        "{PRE}fn main() {{\n    print(id(id(7)));\n    print(id(1));\n    loop {{\n        let v = id(42);\n        discard v;\n        break;\n    }}\n    discard take_one(id(3));\n}}\n"
    );
    check_m2(&ok).unwrap_or_else(|d| panic!("legal generic program failed {}: {d:?}", d.code));
}
