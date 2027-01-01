//! Temporary soundness sweep probe round 15 (will not be merged).
//!
//! Compares three paths on unbridged non-`T` positions that live inside a
//! template body (forced unbridged by `gm_*` template calls or `t` params):
//!   S: definition-site precheck (`Specializer`)
//!   P: plain non-generic function with identical body (ordinary `Checker`)
//!   M: full monomorphized compilation (`main` calls `probe`)
//! `S` and `P` must agree on code/line/column/message/reason/help (repairs are
//! checked by relative slice text so `T: Copy` signature width never fakes a diff).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nvariant ParseError { Bad, Worse }\nfn gm_int<U: Copy>(u: U) -> Int { 1 }\nfn gm_bool<U: Copy>(u: U) -> Bool { true }\nfn gm_id<U: Copy>(u: U) -> U { u }\nfn gm_unit<U: Copy>(u: U) {}\nfn take_b(b: Bool) -> Bool { b }\nfn take_i(v: Int) -> Int { v }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::Bad) } }\nfn u() {}\n";

fn check_src(src: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(src, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repair_texts(source: &str, d: &Diagnostic) -> String {
    let parts: Vec<String> = d
        .repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                format!("replace:{}:{text}", &source[*start..*end])
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect();
    format!("{:?}", parts)
}

fn diag_str(src: &str, cache: &mut HashMap<String, String>) -> String {
    if let Some(s) = cache.get(src) {
        return s.clone();
    }
    let s = match check_src(src) {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{}|{}:{}|{}|{}|{}|{}",
            d.code,
            d.location.line,
            d.location.column,
            d.message,
            d.reason,
            d.help,
            repair_texts(src, &d)
        ),
    };
    cache.insert(src.to_string(), s.clone());
    s
}

// Template `probe` returns `Int` (concrete!) and takes `(n: Int, b: Bool, t: T)`,
// with `t` present in the signature so `tp = "T"` is non-empty, but `t` never
// mentioned in the body unless listed under CONTRACT_E1137.
// Plain control `probe` has `(n: Int, b: Bool, t: Int)` and `-> Int` on the SAME line number.
static CASES: &[(&str, &str, bool)] = &[
    // Nested unbridged `if` / block / `match` expressions in concrete positions
    (
        "let_int_if_mixed_cond",
        "    let x: Int = if gm_bool(n) { gm_int(n) } else { 0 }; print(x);",
        false,
    ),
    (
        "let_bool_if_missing_else",
        "    let x: Bool = if b { gm_int(n) } else { gm_bool(n) }; print(x);",
        false,
    ),
    (
        "if_val_no_else_in_bool_let",
        "    let x: Bool = if b { gm_bool(n) }; print(x);",
        false,
    ),
    (
        "let_bool_if_unit_arm",
        "    let x: Bool = if b { gm_unit(n) } else { true }; print(x);",
        false,
    ),
    (
        "let_int_block_unit_tail",
        "    let x: Int = { let k = gm_int(n); }; print(x);",
        false,
    ),
    (
        "let_bool_block_int_tail",
        "    let x: Bool = { let k = gm_bool(n); 1 }; print(x);",
        false,
    ),
    (
        "let_int_match_bool_arm",
        "    let x: Int = match b { true => { gm_int(n) }, false => { gm_bool(n) } }; print(x);",
        false,
    ),
    (
        "let_int_match_bool_both",
        "    let x: Int = match b { true => { gm_bool(n) }, false => { gm_bool(n) } }; print(x);",
        false,
    ),
    (
        "let_bool_match_int",
        "    let x: Bool = match n { 0 => { gm_bool(n) }, _ => { gm_int(n) } }; print(x);",
        false,
    ),
    (
        "if_cond_if_mixed",
        "    if (if b { gm_int(n) } else { gm_bool(n) }) { print(1); }",
        false,
    ),
    (
        "while_cond_bool_mismatch",
        "    while (gm_int(n)) { break; }",
        false,
    ),
    // `return` in non-T concrete positions inside template -> Int
    (
        "return_if_bool_arm",
        "    if b { return if gm_bool(n) { true } else { gm_int(n) }; }",
        false,
    ),
    (
        "return_block_int_ok",
        "    if n > 0 { return { gm_int(n) }; }",
        false,
    ),
    (
        "return_block_bool_bad",
        "    if n > 0 { return { gm_bool(n) }; }",
        false,
    ),
    (
        "return_if_bool_no_else",
        "    if n > 0 { return if b { 1 }; }",
        false,
    ),
    ("tail_bool_for_int", "    gm_bool(n)", true), // tail replaces `n` line -> use custom tail below
    // Nested calls to ordinary functions with template-call arguments
    (
        "take_i_bool_template_arg",
        "    let x = take_i(gm_bool(n)); print(x);",
        false,
    ),
    (
        "take_b_unit_template_arg",
        "    let x = take_b(gm_unit(n)); print(x);",
        false,
    ),
    (
        "nested_take_b_bin",
        "    let x = take_b(gm_int(n) + gm_bool(n)); print(x);",
        false,
    ),
    (
        "nested_eq_args",
        "    if gm_int(n) == gm_bool(n) { print(1); }",
        false,
    ),
    (
        "nested_ne_unit",
        "    if gm_unit(n) != gm_bool(n) { print(1); }",
        false,
    ),
    // `?` in template returning Int (non-Result enclosing -> E1133)
    (
        "question_in_int_ret",
        "    let x = parse_res(b)?; print(x);",
        false,
    ),
    (
        "question_non_result_in_int",
        "    let x = gm_int(n)?; print(x);",
        false,
    ),
    (
        "question_on_bool_in_int",
        "    let x = true?; print(x);",
        false,
    ),
    // Record fields in unbridged constructor values (with inner gm_* call making whole construct unbridged via a second field)
    (
        "rec_field_1_val_bool",
        "    let p = Point(x: gm_bool(n), y: gm_int(n)); print(p.x);",
        false,
    ),
    (
        "rec_field_2_val_bool",
        "    let p = Point(x: gm_int(n), y: gm_bool(n)); print(p.x);",
        false,
    ),
    (
        "rec_field_2_wrong_and_field_1_bad_shape",
        "    let p = Point(z: 1, y: gm_bool(n)); print(0);",
        false,
    ),
    // Unary and print combinations
    (
        "unary_minus_point_from_call",
        "    let x = -gm_bool(n); print(x);",
        false,
    ),
    (
        "print_bool_and_unit",
        "    print(gm_bool(n), gm_unit(n));",
        false,
    ),
    (
        "print_unit_and_bool",
        "    print(gm_unit(n), gm_bool(n));",
        false,
    ),
];

fn wrap_g(tail: &str, call_in_main: bool) -> String {
    let m = if call_in_main {
        "fn main() { print(probe(1, true, 3)); }\n"
    } else {
        "fn main() {}\n"
    };
    format!("{PRE}fn probe<T: Copy>(n: Int, b: Bool, t: T) -> Int {{\n{tail}\n    n\n}}\n{m}")
}

fn wrap_p(tail: &str) -> String {
    format!("{PRE}fn probe(n: Int, b: Bool, t: Int) -> Int {{\n{tail}\n    n\n}}\nfn main() {{}}\n")
}

#[test]
fn probe_round15_tmp() {
    let mut cache = HashMap::new();
    let mut out = Vec::new();
    let mut exact_ok = 0usize;
    let mut code_diff = 0usize;
    let mut text_diff = 0usize;
    let mut def_miss_plain_fail = 0usize;
    let mut def_fail_plain_ok = 0usize;
    let mut parse_fail = 0usize;
    for &(tag, tail, _custom) in CASES {
        let sg = wrap_g(tail, true);
        let sp = wrap_plain_for(tag, tail);
        let rg = diag_str(&sg, &mut cache);
        let rp = diag_str(&sp, &mut cache);
        if rg.starts_with("E0") || rp.starts_with("E0") {
            parse_fail += 1;
            out.push(format!(
                "PARSE_CODE tag={tag} body={tail}\n  gen={rg}\n  pln={rp}"
            ));
            continue;
        }
        if rg == rp {
            exact_ok += 1;
            continue;
        }
        let gc = rg.split('|').next().unwrap_or("");
        let pc = rp.split('|').next().unwrap_or("");
        if gc == "OK" && pc != "OK" {
            def_miss_plain_fail += 1;
        } else if gc != "OK" && pc == "OK" {
            def_fail_plain_ok += 1;
        }
        if gc != pc {
            code_diff += 1;
            out.push(format!(
                "CODE_DIFF tag={tag}\n  body={tail}\n  gen={rg}\n  pln={rp}"
            ));
        } else {
            text_diff += 1;
            out.push(format!(
                "TEXT_DIFF tag={tag}\n  body={tail}\n  gen={rg}\n  pln={rp}"
            ));
        }
    }
    let summary = format!(
        "R15_SUMMARY total={} exact_ok={} code_diff={} text_diff={} def_miss={} def_false_rej={} parse={} checked={}",
        CASES.len(),
        exact_ok,
        code_diff,
        text_diff,
        def_miss_plain_fail,
        def_fail_plain_ok,
        parse_fail,
        cache.len()
    );
    out.insert(0, summary);
    panic!(
        "SWEEP15_RESULTS_BEGIN\n{}\nSWEEP15_RESULTS_END",
        out.join("\n")
    );
}

fn wrap_plain_for(_tag: &str, tail: &str) -> String {
    wrap_p(tail)
}
