//! Temporary CI verification probe for the second review round (not for merge).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

use super::check::{
    generic_expr_visits, reset_generic_expr_visits, reset_type_state_key_work,
    reset_type_state_visits, type_state_key_frame_work, type_state_key_work, type_state_visits,
};

fn check_m2_result(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn fmt_res(r: &Result<(), Diagnostic>) -> String {
    match r {
        Ok(()) => "OK".to_string(),
        Err(d) => format!(
            "{}@{}:{}({})",
            d.code,
            d.location.line,
            d.location.column,
            d.message.replace('\n', " ")
        ),
    }
}

fn report(tag: &str, src: &str) {
    let r = check_m2_result(src);
    println!("PROBE_R2 [{}] => {}", tag, fmt_res(&r));
}

fn report_triplet(
    tag: &str,
    prelude: &str,
    tmpl_sig: &str,
    tmpl_body: &str,
    concrete_ty: &str,
    main_expr_stmt: &str,
) {
    let uncalled = format!("{prelude}\n{tmpl_sig} {{\n{tmpl_body}\n}}\nfn main() {{}}\n");
    let plain_sig = tmpl_sig
        .replacen("<T: Copy>", "", 1)
        .replace("T", concrete_ty);
    let plain = format!("{prelude}\n{plain_sig} {{\n{tmpl_body}\n}}\nfn main() {{}}\n");
    let called =
        format!("{prelude}\n{tmpl_sig} {{\n{tmpl_body}\n}}\nfn main() {{\n{main_expr_stmt}\n}}\n");
    let r_unc = check_m2_result(&uncalled);
    let r_plain = check_m2_result(&plain);
    let r_called = check_m2_result(&called);
    println!(
        "PROBE_R2_TRIPLET [{}] uncalled={} | plain({concrete_ty})={} | called={}",
        tag,
        fmt_res(&r_unc),
        fmt_res(&r_plain),
        fmt_res(&r_called)
    );
}

#[test]
fn probe_r2_01_nested_recheck_cost_matrix() {
    let prelude = concat!(
        "fn id<U: Copy>(x: U) -> U { x }\n",
        "fn first<U: Copy>(a: U, b: U) -> U { a }\n",
        "fn one() -> Int { 1 }\n",
        "fn two(a: Int, b: Int) -> Int { a + b }\n"
    );
    let leaves = [
        ("lit_1", "1"),
        ("add_1_2", "1 + 2"),
        ("neg_1", "-1"),
        ("block_1", "{ 1 }"),
        ("if_true", "if true { 1 } else { 2 }"),
        ("plain_call", "one()"),
        ("paren_lit", "(((1)))"),
        ("let_block", "{ let a = 1; a }"),
    ];
    for (lname, leaf) in leaves {
        let mut counts = Vec::new();
        for depth in [4usize, 8, 12, 16] {
            let mut e = leaf.to_string();
            for _ in 0..depth {
                e = format!("id({e})");
            }
            let src =
                format!("{prelude}fn f<T: Copy>(x: T) -> Int {{\n    {e}\n}}\nfn main() {{}}\n");
            reset_generic_expr_visits();
            let r = check_m2_result(&src);
            let v = generic_expr_visits();
            assert!(
                r.is_ok(),
                "expected valid nested id for {lname} d={depth}: {r:?}"
            );
            counts.push(v);
        }
        println!(
            "PROBE_R2_COST [id_leaf={lname}] v4={} v8={} v12={} v16={}",
            counts[0], counts[1], counts[2], counts[3]
        );
    }

    for (lname, leaf) in [
        ("lit_1", "1"),
        ("add_1_2", "1 + 2"),
        ("if_true", "if true { 1 } else { 2 }"),
    ] {
        let mut counts = Vec::new();
        for depth in [2usize, 4, 6, 8] {
            let mut e = leaf.to_string();
            for _ in 0..depth {
                e = format!("first(id({e}), id({e}))");
            }
            let src =
                format!("{prelude}fn f<T: Copy>(x: T) -> Int {{\n    {e}\n}}\nfn main() {{}}\n");
            reset_generic_expr_visits();
            let r = check_m2_result(&src);
            let v = generic_expr_visits();
            assert!(r.is_ok(), "fanout valid {lname} d={depth}: {r:?}");
            counts.push(v);
        }
        println!(
            "PROBE_R2_COST [fanout_leaf={lname}] v2={} v4={} v6={} v8={}",
            counts[0], counts[1], counts[2], counts[3]
        );
    }

    let extra = [
        (
            "two_nested_plain",
            "fn f<T: Copy>(x: T) -> Int { two(two(1, 2), two(3, 4)) }",
        ),
        (
            "id_wrapping_binop_outer_T",
            "fn f<T: Copy>(x: T) -> Int { id(1 + 2) + 3 }",
        ),
        (
            "deep_block_tail_calls",
            "fn f<T: Copy>(x: T) -> Int { { id({ id({ id({ id(1 + 2) }) }) }) } }",
        ),
    ];
    for (tag, body) in extra {
        let src = format!("{prelude}{body}\nfn main() {{}}\n");
        reset_generic_expr_visits();
        let r = check_m2_result(&src);
        println!(
            "PROBE_R2_COST [{}] res={} visits={}",
            tag,
            fmt_res(&r),
            generic_expr_visits()
        );
    }
    println!("PROBE_R2_01_DONE");
}

#[test]
fn probe_r2_02_deferred_early_return() {
    let choose_prelude = "fn choose<U: Copy>(o: Option<U>, a: U, b: U) -> U { b }\n";
    report_triplet(
        "P1-02_review_exact",
        choose_prelude,
        "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<Int>",
        "    choose(\n        if flag { Option::None } else { o },\n        Option::None,\n        Option::Some(1)\n    )",
        "Int",
        "discard bad(1, true, Option::Some(1));",
    );
    let cases = [
        (
            "P1-02_var_arg0_plain_o_concrete_U",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<Int> {\n    choose(o, Option::None, Option::Some(1))\n}",
            "Int",
        ),
        (
            "P1-02_var_arg0_bool_lit_concrete_U",
            "fn bad<T: Copy>(x: T, flag: Bool) -> Bool {\n    choose(true, Option::None, Option::Some(1))\n}",
            "Bool",
        ),
        (
            "P1-02_var_arg0_add_concrete_U",
            "fn bad<T: Copy>(x: T, flag: Bool) -> Int {\n    choose(1 + 2, Option::None, Option::Some(1))\n}",
            "Int",
        ),
        (
            "P1-02_var_deferred_second_only_branch_arg0",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<Int> {\n    pick(Option::None, if flag { Option::None } else { o }, Option::Some(1))\n}",
            "Int",
        ),
        (
            "P1-02_var_quad_third_branch_arg0",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Int {\n    quad(Option::None, if flag { true } else { o }, Option::None, Option::Some(1))\n}",
            "Int",
        ),
        (
            "P1-02_ctrl_valid",
            "fn bad<T: Copy>(x: T, flag: Bool, oo: Option<Option<Int>>) -> Option<Int> {\n    choose(if flag { Option::None } else { oo }, Option::None, Option::Some(1))\n}",
            "Int",
        ),
        (
            "P1-02_ctrl_deferred_unresolved",
            "fn bad<T: Copy>() -> Int {\n    choose(Option::None, Option::None, Option::None)\n}",
            "Int",
        ),
    ];
    for (tag, fn_src, cty) in cases {
        let all_prelude = concat!(
            "fn choose<U: Copy>(o: Option<U>, a: U, b: U) -> U { b }\n",
            "fn pick<U: Copy>(a: U, b: U, o: Option<U>) -> U { a }\n",
            "fn quad<U: Copy>(a: U, b: U, c: U, d: U) -> U { d }\n"
        );
        let sig_end = fn_src.find(" {\n").unwrap_or(0);
        let sig = &fn_src[..sig_end];
        let body = &fn_src[sig_end + 3..fn_src.len() - 2];
        let uncalled = format!("{all_prelude}{fn_src}\nfn main() {{}}\n");
        let plain_sig = sig.replacen("<T: Copy>", "", 1).replace("T", cty);
        let plain = format!("{all_prelude}{plain_sig} {{\n{body}\n}}\nfn main() {{}}\n");
        println!(
            "PROBE_R2_TRIPLET [{}] uncalled={} | plain({cty})={}",
            tag,
            fmt_res(&check_m2_result(&uncalled)),
            fmt_res(&check_m2_result(&plain))
        );
    }
    println!("PROBE_R2_02_DONE");
}

#[test]
fn probe_r2_03_symbolic_inference_missing_validation() {
    let prelude = concat!(
        "fn take<U: Copy>(o: Option<U>, d: U) -> U { d }\n",
        "fn pair_u<U: Copy>(a: U, b: U) -> U { b }\n",
        "fn wrap<U: Copy>(o: Option<U>) -> U { o }\n"
    );
    let cases = [
        (
            "P1-03_review_exact",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<T> {\n    take(if flag { Option::None } else { o }, Option::Some(x))\n}",
            "take(Option::Some(Option::Some(1)), Option::Some(1))",
            "Option<Int>",
        ),
        (
            "P1-03_var_plain_o_vs_U_eq_OptionT",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> Option<T> {\n    take(o, Option::Some(x))\n}",
            "take(Option::Some(1), Option::Some(1))",
            "Option<Int>",
        ),
        (
            "P1-03_var_plain_int_vs_U_eq_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(1, x)\n}",
            "pair_u(1, x)",
            "Int",
        ),
        (
            "P1-03_var_bool_vs_U_eq_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(true, x)\n}",
            "pair_u(true, x)",
            "Int",
        ),
        (
            "P1-03_var_option_int_vs_U_eq_OptionT",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> T {\n    pair_u(o, Option::Some(x))\n}",
            "pair_u(o, Option::Some(x))",
            "Option<Int>",
        ),
        (
            "P1-03_var_OptionNone_vs_bare_U_when_symbolic",
            "fn bad<T: Copy>(x: T) -> Option<T> {\n    pair_u(Option::None, x)\n}",
            "pair_u(Option::None, Option::Some(1))",
            "Int",
        ),
        (
            "P1-03_var_OptionSome_of_int_vs_OptionU_sym",
            "fn bad<T: Copy>(x: T) -> Option<T> {\n    wrap(if true { Option::Some(1) } else { Option::Some(x) })\n}",
            "wrap(if true { Option::Some(1) } else { Option::Some(x) })",
            "Int",
        ),
        (
            "P1-03_var_OptionSome_x_into_U_when_U_is_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(Option::Some(x), x)\n}",
            "pair_u(Option::Some(x), x)",
            "Int",
        ),
        (
            "P1-03_var_nested_OptionU_vs_OptionInt_deep",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> Option<Option<T>> {\n    pair_u(o, Option::Some(Option::Some(x)))\n}",
            "pair_u(o, Option::Some(Option::Some(x)))",
            "Option<Int>",
        ),
        (
            "P1-03_ctrl_valid_sym",
            "fn bad<T: Copy>(x: T, o: Option<T>, flag: Bool) -> T {\n    pair_u(if flag { x } else { o }, x)\n}",
            "pair_u(if flag { x } else { o }, x)",
            "Int",
        ),
        (
            "P1-03_ctrl_valid_U_OptionT",
            "fn bad<T: Copy>(x: T, oo: Option<Option<T>>) -> Option<T> {\n    take(oo, Option::Some(x))\n}",
            "take(oo, Option::Some(x))",
            "Option<Int>",
        ),
    ];
    for (tag, fn_src, call_expr, cty) in cases {
        let sig_end = fn_src.find(" {\n").unwrap_or(0);
        let sig = &fn_src[..sig_end];
        let body = &fn_src[sig_end + 3..fn_src.len() - 2];
        let uncalled = format!("{prelude}{fn_src}\nfn main() {{}}\n");
        let plain_sig = sig.replacen("<T: Copy>", "", 1).replace("T", cty);
        let plain = format!("{prelude}{plain_sig} {{\n{body}\n}}\nfn main() {{}}\n");
        let called = format!("{prelude}{fn_src}\nfn main() {{\n    discard {call_expr};\n}}\n");
        println!(
            "PROBE_R2_TRIPLET [{}] uncalled={} | plain({cty})={} | called={}",
            tag,
            fmt_res(&check_m2_result(&uncalled)),
            fmt_res(&check_m2_result(&plain)),
            fmt_res(&check_m2_result(&called))
        );
    }
    println!("PROBE_R2_03_DONE");
}

#[test]
fn probe_r2_04_scope_version_cost_and_interner_lifetime() {
    let mut results = Vec::new();
    for n in [64usize, 128, 256, 512] {
        let mut src = String::from("fn chain<T: Copy>(t: T) -> T {\n    let v0 = t;\n");
        for i in 1..n {
            src.push_str(&format!(
                "    let v{i} = {{ let u{i} = v{}; if true {{ t }} else {{ v{} }} }};\n",
                i - 1,
                i - 1
            ));
        }
        src.push_str(&format!(
            "    v{}\n}}\nfn main() {{ discard chain(1); }}\n",
            n - 1
        ));
        reset_type_state_key_work();
        reset_type_state_visits();
        let r = check_m2_result(&src);
        let frame_work = type_state_key_frame_work();
        let key_calls = type_state_key_work();
        let visits = type_state_visits();
        assert!(r.is_ok(), "symbolic chain n={n} must be valid: {r:?}");
        let ilen = crate::sema::check::probe_frame_interner_len();
        results.push((n, frame_work, key_calls, visits, ilen));
        println!(
            "PROBE_R2_ENV [sym_chain] n={n} frame_log_entries_built={frame_work} key_calls={key_calls} type_state_visits={visits} interner_entries_after={ilen}"
        );
    }
    let n = 512;
    let mut src2 = String::from("fn chain<T: Copy>(t: T) -> T {\n    let v0 = t;\n");
    for i in 1..n {
        src2.push_str(&format!(
            "    let v{i} = {{ let u{i} = v{}; if true {{ t }} else {{ v{} }} }};\n",
            i - 1,
            i - 1
        ));
    }
    src2.push_str(&format!(
        "    v{}\n}}\nfn main() {{ discard chain(1); }}\n",
        n - 1
    ));
    let _ = check_m2_result(&src2);
    println!(
        "PROBE_R2_ENV [interner_after_second_compile_same_program] entries={}",
        crate::sema::check::probe_frame_interner_len()
    );
    println!("PROBE_R2_04_DONE");
}

fn wrap_parens(expr: &str, n: usize) -> String {
    let mut s = expr.to_string();
    for _ in 0..n {
        s = format!("({s})");
    }
    s
}

fn wrap_blocks(expr: &str, n: usize) -> String {
    let mut s = expr.to_string();
    for _ in 0..n {
        s = format!("{{ {s} }}");
    }
    s
}

#[test]
fn probe_r2_05_depth_truncation_32() {
    for kind in ["paren", "block", "nested_if"] {
        for n in [0usize, 1, 31, 32, 33, 34, 40, 100] {
            let inner = match kind {
                "paren" => wrap_parens("Option::None", n),
                "block" => wrap_blocks("Option::None", n),
                _ => {
                    let mut s = "Option::None".to_string();
                    for _ in 0..n {
                        s = format!("if b {{ {s} }} else {{ Option::None }}");
                    }
                    s
                }
            };
            let src = format!(
                "fn bad<T: Copy>(x: T, b: Bool) -> Option<T> {{\n    if b {{ {inner} }} else {{ x }}\n}}\nfn main() {{}}\n"
            );
            report(&format!("P2-02_opt_none_join_{kind}_depth_{n}"), &src);
        }
    }
    for n in [32usize, 33, 64] {
        let inner = wrap_parens("Option::Some(1)", n);
        let src = format!(
            "fn bad<T: Copy>(x: T, b: Bool, o: Option<T>) -> Option<T> {{\n    if b {{ {inner} }} else {{ o }}\n}}\nfn main() {{}}\n"
        );
        report(&format!("P2-02_option_inner_mismatch_paren_{n}"), &src);

        let deep_x = wrap_parens("x", n);
        let src2 = format!(
            "fn bad<T: Copy>(x: T, b: Bool) -> Int {{\n    if b {{ {deep_x} }} else {{ 1 }}\n}}\nfn main() {{}}\n"
        );
        report(
            &format!("P2-02_tail_symbolic_if_paren_{n}_in_Int_ret"),
            &src2,
        );

        let deep_x_blk = wrap_blocks("x", n);
        let src3 = format!(
            "fn bad<T: Copy>(x: T, b: Bool) -> Int {{\n    if b {{ {deep_x_blk} }} else {{ 1 }}\n}}\nfn main() {{}}\n"
        );
        report(
            &format!("P2-02_tail_symbolic_if_block_{n}_in_Int_ret"),
            &src3,
        );
    }

    for n in [510usize, 512, 513, 514, 520] {
        let p = wrap_parens("1", n);
        let src = format!("fn main() {{ let x = {p}; discard x; }}\n");
        report(&format!("P2-02_parser_paren_ceiling_{n}"), &src);
    }
    println!("PROBE_R2_05_DONE");
}

#[test]
fn probe_r2_06_expansion_diagnostic_order() {
    let prelude = concat!(
        "variant ParseError { Bad }\n",
        "fn read() -> Result<Int, ParseError> { Result::Ok(1) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn take_int(a: Int) -> Int { a }\n",
        "fn zero_args() -> Int { 0 }\n",
        "fn two_ints(a: Int, b: Int) -> Int { a + b }\n"
    );
    let snippets = [
        (
            "P2-03_review_missing_outer",
            "fn main() {\n    print(missing(id(read())));\n}",
        ),
        (
            "P2-03_alone_top_level_discard",
            "fn main() {\n    discard id(read());\n}",
        ),
        (
            "P2-03_alone_let_init",
            "fn main() {\n    let x = id(read());\n    discard x;\n}",
        ),
        (
            "P2-03_known_outer_wrong_arity",
            "fn main() {\n    print(zero_args(id(read())));\n}",
        ),
        (
            "P2-03_unknown_callee_two_args",
            "fn main() {\n    print(missing2(1, id(read())));\n}",
        ),
        (
            "P2-03_first_arg_concrete_err_second_noncopy",
            "fn main() {\n    print(two_ints(true, id(read())));\n}",
        ),
        (
            "P2-03_second_arg_concrete_err_first_noncopy",
            "fn main() {\n    print(two_ints(id(read()), true));\n}",
        ),
        (
            "P2-03_binary_left_wrong_type",
            "fn main() {\n    print(true + id(read()));\n}",
        ),
        (
            "P2-03_if_cond_noncopy",
            "fn main() {\n    if id(read()) { print(1); }\n}",
        ),
        (
            "P2-03_noncopy_is_ok_top_level",
            "fn main() {\n    print(id(read()));\n}",
        ),
        (
            "P2-03_inner_noncopy_in_template_called",
            "fn f<T: Copy>(x: T) -> Int {\n    id(read())\n}\nfn main() {\n    print(f(1));\n}",
        ),
        (
            "P2-03_inner_noncopy_in_template_uncalled",
            "fn f<T: Copy>(x: T) -> Int {\n    id(read())\n}\nfn main() {}",
        ),
        (
            "P2-03_plain_non_generic_missing_vs_type_err",
            "fn main() {\n    print(missing(read()));\n}",
        ),
        (
            "P2-03_plain_non_generic_arity_vs_type_err",
            "fn main() {\n    print(zero_args(read()));\n}",
        ),
        (
            "P2-03_noncopy_nested_option_result",
            "fn main() {\n    print(missing(id(Option::Some(read()))));\n}",
        ),
    ];
    for (tag, main_src) in snippets {
        let src = format!("{prelude}{main_src}\n");
        report(tag, &src);
    }
    println!("PROBE_R2_06_DONE");
}
