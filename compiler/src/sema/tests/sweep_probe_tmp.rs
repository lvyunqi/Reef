//! TEMPORARY exploration probe round 12b (closed unmerged after CI log capture).

use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nfn id_g<U: Copy>(u: U) -> U { u }\nfn id_int(u: Int) -> Int { u }\nfn ret_u<U: Copy>(u: U) -> Option<U> { Option::Some(u) }\nfn ret_u_int(u: Int) -> Option<Int> { Option::Some(u) }\nfn u() {}\n";
const PRE_CTRL: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int) }\nfn id_g<U: Copy>(u: U) -> U { u }\nfn id_int(u: Int) -> Int { u }\nfn ret_u<U: Copy>(u: U) -> Option<U> { Option::Some(u) }\nfn ret_u_int(u: Int) -> Option<Int> { Option::Some(u) }\nfn u() {}\n\nfn fi_x(u: Int) -> Int { u }\nfn r_uts(u: Int) -> Option<Int> { Option::Some(u) }\n";
static CASES: &[(&str, &str, &str, Option<&str>)] = &[
    (
        "ctx_let_bool_id_g",
        "",
        "let x: Bool = id_g; print(0);",
        Some("let x: Bool = fi_x; print(0);"),
    ),
    (
        "ctx_let_bool_ret_u",
        "",
        "let x: Bool = ret_u; print(0);",
        Some("let x: Bool = r_uts; print(0);"),
    ),
    (
        "ctx_let_int_id_g",
        "",
        "let x: Int = id_g; print(x);",
        Some("let x: Int = fi_x; print(x);"),
    ),
    (
        "ctx_let_int_ret_u",
        "",
        "let x: Int = ret_u; print(x);",
        Some("let x: Int = r_uts; print(x);"),
    ),
    (
        "ctx_assign_bool_id_g",
        "",
        "let mut x = false; x = id_g; print(0);",
        Some("let mut x = false; x = fi_x; print(0);"),
    ),
    (
        "ctx_assign_bool_ret_u",
        "",
        "let mut x = false; x = ret_u; print(0);",
        Some("let mut x = false; x = r_uts; print(0);"),
    ),
    (
        "ctx_if_cond_id_g",
        "",
        "if id_g { print(1); }",
        Some("if fi_x { print(1); }"),
    ),
    (
        "ctx_if_cond_ret_u",
        "",
        "if ret_u { print(1); }",
        Some("if r_uts { print(1); }"),
    ),
    (
        "ctx_call_arg_bool_id_g",
        "",
        "let b = id_int(id_g); discard b;",
        Some("let b = id_int(fi_x); discard b;"),
    ),
    (
        "ctx_call_arg_bool_ret_u",
        "",
        "let b = id_int(ret_u); discard b;",
        Some("let b = id_int(r_uts); discard b;"),
    ),
    (
        "ctx_paren_return_id_g",
        " -> Int",
        "return (id_g);",
        Some("return (fi_x);"),
    ),
    (
        "ctx_paren_return_ret_u",
        " -> Int",
        "return (ret_u);",
        Some("return (r_uts);"),
    ),
    (
        "ctx_discard_stmt_id_g",
        "",
        "discard id_g;",
        Some("discard fi_x;"),
    ),
    (
        "ctx_discard_stmt_ret_u",
        "",
        "discard ret_u;",
        Some("discard r_uts;"),
    ),
    (
        "ctx_block_tail_discard_id_g",
        "",
        "{ id_g }",
        Some("{ fi_x }"),
    ),
    (
        "ctx_block_tail_discard_ret_u",
        "",
        "{ ret_u }",
        Some("{ r_uts }"),
    ),
    (
        "order_e1101_let_bool_later_discard id_g;",
        "",
        "let a: Int = true; discard id_g;",
        None,
    ),
    (
        "order_e1101_let_bool_later_let z = id_g;",
        "",
        "let a: Int = true; let z = id_g;",
        None,
    ),
    (
        "order_e1101_let_bool_later_id_g = 1;",
        "",
        "let a: Int = true; id_g = 1;",
        None,
    ),
    (
        "order_e1101_let_bool_later_id_g(x: 1);",
        "",
        "let a: Int = true; id_g(x: 1);",
        None,
    ),
    (
        "order_e1101_let_bool_later_discard ret_u;",
        "",
        "let a: Int = true; discard ret_u;",
        None,
    ),
    (
        "order_e1101_let_bool_later_let z = abc__mono_9();",
        "",
        "let a: Int = true; let z = abc__mono_9();",
        None,
    ),
    (
        "order_e1101_let_bool_later_abc__mono_9();",
        "",
        "let a: Int = true; abc__mono_9();",
        None,
    ),
    (
        "order_e1101_let_bool_later_if abc__mono_9() { }",
        "",
        "let a: Int = true; if abc__mono_9() { }",
        None,
    ),
    (
        "order_e1001_missing_var_later_discard id_g;",
        "",
        "let a = missing_xyz; discard id_g;",
        None,
    ),
    (
        "order_e1001_missing_var_later_let z = id_g;",
        "",
        "let a = missing_xyz; let z = id_g;",
        None,
    ),
    (
        "order_e1001_missing_var_later_id_g = 1;",
        "",
        "let a = missing_xyz; id_g = 1;",
        None,
    ),
    (
        "order_e1001_missing_var_later_id_g(x: 1);",
        "",
        "let a = missing_xyz; id_g(x: 1);",
        None,
    ),
    (
        "order_e1001_missing_var_later_discard ret_u;",
        "",
        "let a = missing_xyz; discard ret_u;",
        None,
    ),
    (
        "order_e1001_missing_var_later_let z = abc__mono_9();",
        "",
        "let a = missing_xyz; let z = abc__mono_9();",
        None,
    ),
    (
        "order_e1001_missing_var_later_abc__mono_9();",
        "",
        "let a = missing_xyz; abc__mono_9();",
        None,
    ),
    (
        "order_e1001_missing_var_later_if abc__mono_9() { }",
        "",
        "let a = missing_xyz; if abc__mono_9() { }",
        None,
    ),
    (
        "order_e1002_missing_call_later_discard id_g;",
        "",
        "let a = missing_fn_abc(); discard id_g;",
        None,
    ),
    (
        "order_e1002_missing_call_later_let z = id_g;",
        "",
        "let a = missing_fn_abc(); let z = id_g;",
        None,
    ),
    (
        "order_e1002_missing_call_later_id_g = 1;",
        "",
        "let a = missing_fn_abc(); id_g = 1;",
        None,
    ),
    (
        "order_e1002_missing_call_later_id_g(x: 1);",
        "",
        "let a = missing_fn_abc(); id_g(x: 1);",
        None,
    ),
    (
        "order_e1002_missing_call_later_discard ret_u;",
        "",
        "let a = missing_fn_abc(); discard ret_u;",
        None,
    ),
    (
        "order_e1002_missing_call_later_let z = abc__mono_9();",
        "",
        "let a = missing_fn_abc(); let z = abc__mono_9();",
        None,
    ),
    (
        "order_e1002_missing_call_later_abc__mono_9();",
        "",
        "let a = missing_fn_abc(); abc__mono_9();",
        None,
    ),
    (
        "order_e1002_missing_call_later_if abc__mono_9() { }",
        "",
        "let a = missing_fn_abc(); if abc__mono_9() { }",
        None,
    ),
    (
        "order_e1101_after_print_later_discard id_g;",
        "",
        "print(1); let a: Int = true; discard id_g;",
        None,
    ),
    (
        "order_e1101_after_print_later_let z = id_g;",
        "",
        "print(1); let a: Int = true; let z = id_g;",
        None,
    ),
    (
        "order_e1101_after_print_later_id_g = 1;",
        "",
        "print(1); let a: Int = true; id_g = 1;",
        None,
    ),
    (
        "order_e1101_after_print_later_id_g(x: 1);",
        "",
        "print(1); let a: Int = true; id_g(x: 1);",
        None,
    ),
    (
        "order_e1101_after_print_later_discard ret_u;",
        "",
        "print(1); let a: Int = true; discard ret_u;",
        None,
    ),
    (
        "order_e1101_after_print_later_let z = abc__mono_9();",
        "",
        "print(1); let a: Int = true; let z = abc__mono_9();",
        None,
    ),
    (
        "order_e1101_after_print_later_abc__mono_9();",
        "",
        "print(1); let a: Int = true; abc__mono_9();",
        None,
    ),
    (
        "order_e1101_after_print_later_if abc__mono_9() { }",
        "",
        "print(1); let a: Int = true; if abc__mono_9() { }",
        None,
    ),
    (
        "monoctx_let_int_ab__mono_1",
        "",
        "let x: Int = ab__mono_1(1); print(x);",
        Some("let x: Int = ab_unknown_xx(1); print(x);"),
    ),
    (
        "monoctx_if_cond_ab__mono_1",
        "",
        "if ab__mono_1(1) { print(1); }",
        Some("if ab_unknown_xx(1) { print(1); }"),
    ),
    (
        "monoctx_paren_ab__mono_1",
        "",
        "let x = (ab__mono_1(1)); print(x);",
        Some("let x = (ab_unknown_xx(1)); print(x);"),
    ),
    (
        "monoctx_let_int_zz__mono_99",
        "",
        "let x: Int = zz__mono_99(1); print(x);",
        Some("let x: Int = zz_unknown_99(1); print(x);"),
    ),
    (
        "monoctx_if_cond_zz__mono_99",
        "",
        "if zz__mono_99(1) { print(1); }",
        Some("if zz_unknown_99(1) { print(1); }"),
    ),
    (
        "monoctx_paren_zz__mono_99",
        "",
        "let x = (zz__mono_99(1)); print(x);",
        Some("let x = (zz_unknown_99(1)); print(x);"),
    ),
];

fn diag_str(src: &str, cache: &mut HashMap<String, String>) -> String {
    if let Some(s) = cache.get(src) {
        return s.clone();
    }
    let s = match lex_with_edition(src, Edition::M2) {
        Err(d) => format!(
            "PARSE|{}|{}:{}|{}",
            d.code, d.location.line, d.location.column, d.message
        ),
        Ok(toks) => match parse_with_edition(&toks, Edition::M2) {
            Err(d) => format!(
                "PARSE|{}|{}:{}|{}",
                d.code, d.location.line, d.location.column, d.message
            ),
            Ok(p) => match super::check::check_with_edition(&p, Edition::M2) {
                Ok(_) => "OK".to_string(),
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
            },
        },
    };
    cache.insert(src.to_string(), s.clone());
    s
}

#[test]
fn probe_round12_tmp() {
    let mut cache = HashMap::new();
    let mut out = Vec::new();
    let mut diffs = 0usize;
    let mut parses = 0usize;
    for &(tag, rt, b1, b2_opt) in CASES {
        let retsig = if rt.is_empty() {
            String::new()
        } else {
            format!(" -> {rt}")
        };
        // Plain head with spaces to align body column with fn f<T: Copy> vs fn f (no, template body check skipped by nc, plain fn checked after expansion)
        let s1 = format!(
            "{PRE}fn host({params}){retsig} {{\n{b1}\n}}\nfn main() {{}}\n",
            params = "p: Int"
        );
        let r1 = diag_str(&s1, &mut cache);
        if r1.starts_with("PARSE|") {
            parses += 1;
            out.push(format!("PARSE_TARGET tag={tag} r1={r1} body={b1}"));
        }
        if let Some(b2) = b2_opt {
            let s2 = format!(
                "{PRE_CTRL}fn host({params}){retsig} {{\n{b2}\n}}\nfn main() {{}}\n",
                params = "p: Int"
            );
            let r2 = diag_str(&s2, &mut cache);
            if r2.starts_with("PARSE|") {
                parses += 1;
                out.push(format!("PARSE_CTRL tag={tag} r2={r2}"));
            }
            let r1_norm = r1.replace("id_g", "fn_x").replace("ret_u", "r_utx");
            if r1_norm != r2 {
                diffs += 1;
                out.push(format!(
                    "=== DIFF tag={tag} ===\n  target({}): {}\n  ctrl  ({}): {}",
                    b1, r1, b2, r2
                ));
            }
        } else {
            // For order cases, check whether r1 reports the FIRST statement error or the later template/mono error.
            let first_code = b1.split(" ").next().unwrap_or("");
            let expected_prefix = if first_code.starts_with("let") {
                if b1.contains("missing_xyz") {
                    "E1001"
                } else if b1.contains("missing_fn_abc") {
                    "E1002"
                } else {
                    "E1101"
                }
            } else {
                "E1101"
            };
            if !r1.starts_with(expected_prefix) {
                diffs += 1;
                out.push(format!("=== ORDER_VIOLATION tag={tag} expected={expected_prefix} ===\n  actual: {}\n  body: {}", r1, b1));
            }
        }
    }
    let summary = format!(
        "R12_SUMMARY cases={} diffs={} parses={} checked={}",
        CASES.len(),
        diffs,
        parses,
        cache.len()
    );
    out.insert(0, summary);
    panic!(
        "SWEEP12_RESULTS_BEGIN\n{}\nSWEEP12_RESULTS_END",
        out.join("\n")
    );
}
