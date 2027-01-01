//! Temporary soundness sweep probe round 13 (will not be merged).
//!
//! Tests positions where `gm_*(...)` template calls return concrete non-`T`
//! types (`Int`, `Bool`, `Point`, `Option<Int>`) so the template's own walker
//! (`check_expr_bound` and friends, non-bridged because `gm_*` are templates)
//! handles pure non-`T` positions, then compares byte-for-byte against the
//! ordinary `Checker` on an identical non-generic function with matching
//! parameter names (`n: Int, t: Int`).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Shape { Circle(Int), Empty }\nvariant ParseError { Bad, Worse }\nfn gm_int<U: Copy>(u: U) -> Int { 1 }\nfn gm_bool<U: Copy>(u: U) -> Bool { true }\nfn gm_point<U: Copy>(u: U) -> Point { Point(x: 1, y: 2) }\nfn gm_opti<U: Copy>(u: U) -> Option<Int> { Option::Some(1) }\nfn gm_unit<U: Copy>(u: U) {}\nfn id_g<U: Copy>(u: U) -> U { u }\nfn take_b(b: Bool) -> Bool { b }\nfn u() {}\n";

fn check_src(src: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(src, Edition::M2).map_err(|d| d)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn diag_str(src: &str, cache: &mut HashMap<String, String>) -> String {
    if let Some(s) = cache.get(src) {
        return s.clone();
    }
    let s = match check_src(src) {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{}|{}:{}|{}|{}|{}|{:?}",
            d.code,
            d.location.line,
            d.location.column,
            d.message,
            d.reason,
            d.help,
            d.repairs()
        ),
    };
    cache.insert(src.to_string(), s.clone());
    s
}

fn wrap_gen(tail: &str, main_extra: &str) -> String {
    format!(
        "{PRE}fn probe<T: Copy>(n: Int, t: T) -> Int {{\n    let k = 3;\n{tail}\n    n\n}}\nfn main() {{\n    print(probe(2, 5));\n{main_extra}\n}}\n"
    )
}

fn wrap_plain(tail: &str) -> String {
    format!(
        "{PRE}fn probe(n: Int, t: Int) -> Int {{\n    let k = 3;\n{tail}\n    n\n}}\nfn main() {{}}\n"
    )
}

static CASES: &[(&str, &str)] = &[
    // 1. Operator operand contexts (unbridged because gm_int is a template call)
    ("op_add_l", "    let x = gm_int(t) + true; print(x);"),
    ("op_add_r", "    let x = true + gm_int(1); print(x);"),
    (
        "op_eq_mixed",
        "    let x = (gm_int(1) == gm_bool(1)); print(x);",
    ),
    (
        "op_eq_unit",
        "    let x = (gm_unit(1) == gm_int(1)); print(x);",
    ),
    (
        "op_eq_unit_r",
        "    let x = (gm_int(1) == gm_unit(1)); print(x);",
    ),
    ("op_sub_point", "    let x = gm_point(1) - 1; print(x);"),
    (
        "op_and_int",
        "    let x = gm_int(1) && gm_bool(1); print(x);",
    ),
    (
        "op_or_bool_int",
        "    let x = gm_bool(1) || gm_int(1); print(x);",
    ),
    ("op_lt_unit", "    let x = gm_unit(1) < 2; print(x);"),
    ("un_neg_bool", "    let x = -gm_bool(1); print(x);"),
    ("un_not_int", "    let x = !gm_int(1); print(x);"),
    ("un_neg_unit", "    let x = -gm_unit(1); print(x);"),
    // 2. Call argument contexts, arity, unknown/local callee
    ("call_arg_b_int", "    let b = take_b(gm_int(1)); print(0);"),
    ("call_arg_arity", "    let b = take_b(1, 2); print(0);"),
    (
        "call_arg_inner_err",
        "    let b = take_b(missing_var_x); print(0);",
    ),
    ("call_arg_unit", "    let b = take_b(gm_unit(1)); print(0);"),
    ("local_as_fn", "    let b = n(1); print(0);"),
    ("local_as_fn_cond", "    if n(1) { print(0); }"),
    (
        "unknown_callee_bool",
        "    let b = no_such_fn_qq(1); print(0);",
    ),
    // 3. Condition contexts (`if`/`while`) for non-T expressions containing template calls
    ("if_int", "    if gm_int(1) { print(1); }"),
    ("while_int", "    while gm_int(1) { break; }"),
    ("if_unit_call", "    if gm_unit(1) { print(1); }"),
    ("if_opt", "    if gm_opti(1) { print(1); }"),
    ("if_point", "    if gm_point(1) { print(1); }"),
    ("if_paren_print", "    if (print(1)) { print(0); }"),
    ("if_print_err", "    if print(true + 1) { print(0); }"),
    ("if_eq_unit", "    if gm_unit(1) == 1 { print(0); }"),
    // 4. Print argument positions with concrete types from template calls
    ("print_int_ok_unit_bad", "    print(gm_int(1), gm_unit(1));"),
    ("print_unit_bad_first", "    print(gm_unit(1), true + 1);"),
    ("print_rec_arg", "    print(gm_point(1));"),
    ("print_opt_arg", "    print(gm_opti(1));"),
    ("print_nested_print", "    print(print(1));"),
    // 5. Let initializer and assignment fit (non-T annotation/variable)
    (
        "let_annot_bool_int",
        "    let x: Bool = gm_int(1); print(x);",
    ),
    (
        "let_annot_int_bool",
        "    let x: Int = gm_bool(1); print(x);",
    ),
    (
        "let_annot_point_int",
        "    let x: Point = gm_int(1); print(0);",
    ),
    ("assign_immut_param", "    n = gm_int(1);"),
    ("assign_immut_let", "    k = gm_int(1);"),
    (
        "assign_type_bool",
        "    let mut m = true; m = gm_int(1); print(m);",
    ),
    ("let_unit_init", "    let x = gm_unit(1); print(0);"),
    (
        "let_annot_unit_init",
        "    let x: Int = gm_unit(1); print(0);",
    ),
    // 6. Return value and discard statement positions (template return is Int)
    ("ret_bool_expr", "    if n > 0 { return gm_bool(1); }"),
    ("ret_unit_call", "    if n > 0 { return gm_unit(1); }"),
    ("ret_point_call", "    if n > 0 { return gm_point(1); }"),
    ("discard_unit_call", "    discard gm_unit(1);"),
    ("discard_int_call", "    discard gm_int(1);"),
    ("discard_print_ok_arg", "    discard print(1);"),
    ("discard_paren_unit", "    discard (gm_unit(1));"),
    ("implicit_expr_unit", "    gm_unit(1);"),
    ("implicit_expr_int", "    gm_int(1);"),
    // 7. Field projection & record construction order (template calls inside)
    ("field_on_int_call", "    let z = gm_int(1).x; print(z);"),
    (
        "field_missing_on_pt",
        "    let z = gm_point(1).missing; print(z);",
    ),
    (
        "construct_field_order",
        "    let p = Point(y: gm_int(1), x: 2); print(p.x);",
    ),
    (
        "construct_field_dup",
        "    let p = Point(x: 1, x: gm_int(1)); print(p.x);",
    ),
    (
        "construct_unknown_f",
        "    let p = Point(z: gm_int(1), x: 1); print(0);",
    ),
    (
        "construct_val_type",
        "    let p = Point(x: gm_bool(1), y: 2); print(p.x);",
    ),
    ("construct_fn_named", "    let p = gm_int(x: 1); print(0);"),
    // 8. Loops, break/continue outside loop, unreachable tail
    ("break_outside", "    if n > 0 { break; }"),
    (
        "continue_outside",
        "    loop { if n > 0 { break; } } continue;",
    ),
    (
        "loop_inner_err",
        "    loop { let q: Bool = gm_int(1); break; }",
    ),
    ("unreachable_stmt_err", "    while n > 0 { return n; }"),
];

#[test]
fn probe_round13_tmp() {
    let mut cache = HashMap::new();
    let mut out = Vec::new();
    let mut same = 0usize;
    let mut diff_code = 0usize;
    let mut diff_text = 0usize;
    let mut parse_cnt = 0usize;
    for &(tag, tail) in CASES {
        let sg = wrap_gen(tail, "");
        let sp = wrap_plain(tail);
        let rg = diag_str(&sg, &mut cache);
        let rp = diag_str(&sp, &mut cache);
        // Also check main-caller plain non-generic copy without template calls replaced (instances checked by Checker)
        let smain = wrap_gen(tail, "    print(probe(true, false));");
        let rm = diag_str(&smain, &mut cache);
        if rg.starts_with("E0") {
            parse_cnt += 1;
        }
        if rg == rp {
            same += 1;
            continue;
        }
        let gc = rg.split('|').next().unwrap_or("").to_string();
        let pc = rp.split('|').next().unwrap_or("").to_string();
        // Contract whitelist: E1137 is allowed to appear in S when template mentions t (none here use t directly)
        if gc != pc {
            diff_code += 1;
            out.push(format!(
                "CODE_DIFF tag={tag}\n  body: {tail}\n  gen : {rg}\n  pln : {rp}\n  inst: {rm}"
            ));
        } else {
            diff_text += 1;
            out.push(format!("TEXT_DIFF tag={tag} code={gc}\n  body: {tail}\n  gen : {rg}\n  pln : {rp}\n  inst: {rm}"));
        }
    }
    let summary = format!(
        "R13_SUMMARY total={} exact_ok={} diff_code={} diff_text={} parse_codes={}",
        CASES.len(),
        same,
        diff_code,
        diff_text,
        parse_cnt
    );
    out.insert(0, summary);
    panic!(
        "SWEEP13_RESULTS_BEGIN\n{}\nSWEEP13_RESULTS_END",
        out.join("\n")
    );
}
