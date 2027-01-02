//! Temporary CI verification probe round 2 (not for merge).

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2_inner(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("probe source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

/// Runs check on a 64 MiB stack thread, mirroring `driver.rs`'s PIPELINE_STACK_SIZE.
fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let src = source.to_string();
    let h = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || check_m2_inner(&src))
        .expect("spawn worker");
    h.join().expect("worker thread did not panic/abort")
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
    let r = check_m2(src);
    println!("PROBE2 [{}] => {}", tag, fmt_res(&r));
}

fn triplet3(tag: &str, prelude: &str, fn_src: &str, call_with_concrete: &str, cty: &str) {
    let sig_end = fn_src.find(" {\n").unwrap_or(0);
    let sig = &fn_src[..sig_end];
    let body = &fn_src[sig_end + 3..fn_src.len() - 2];
    let uncalled = format!("{prelude}{fn_src}\nfn main() {{}}\n");
    let plain_sig = sig.replacen("<T: Copy>", "", 1).replace("T", cty);
    let plain = format!("{prelude}{plain_sig} {{\n{body}\n}}\nfn main() {{}}\n");
    let called =
        format!("{prelude}{fn_src}\nfn main() {{\n    discard {call_with_concrete};\n}}\n");
    println!(
        "PROBE2_T [{}] uncalled={} | plain({cty})={} | called={}",
        tag,
        fmt_res(&check_m2(&uncalled)),
        fmt_res(&check_m2(&plain)),
        fmt_res(&check_m2(&called))
    );
}

#[test]
fn probe2_p1_03_symbolic_matrix() {
    let prelude = concat!(
        "fn take<U: Copy>(o: Option<U>, d: U) -> U { d }\n",
        "fn pair_u<U: Copy>(a: U, b: U) -> U { b }\n",
        "fn wrap<U: Copy>(o: Option<U>) -> Option<U> { o }\n"
    );
    let cases = [
        (
            "P1-03_review_exact",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<T> {\n    take(if flag { Option::None } else { o }, Option::Some(x))\n}",
            "take(Option::Some(Option::Some(1)), Option::Some(1))",
            "Option<Int>",
        ),
        (
            "P1-03_plain_o_vs_U_eq_OptionT",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> Option<T> {\n    take(o, Option::Some(x))\n}",
            "take(Option::Some(1), Option::Some(1))",
            "Option<Int>",
        ),
        (
            "P1-03_plain_int_vs_U_eq_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(1, x)\n}",
            "pair_u(1, x)",
            "Int",
        ),
        (
            "P1-03_bool_vs_U_eq_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(true, x)\n}",
            "pair_u(true, x)",
            "Int",
        ),
        (
            "P1-03_option_int_vs_U_eq_OptionT",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> T {\n    pair_u(o, Option::Some(x))\n}",
            "pair_u(o, Option::Some(x))",
            "Option<Int>",
        ),
        (
            "P1-03_OptionNone_vs_bare_U_sym",
            "fn bad<T: Copy>(x: T) -> Option<T> {\n    pair_u(Option::None, x)\n}",
            "pair_u(Option::None, Option::Some(1))",
            "Int",
        ),
        (
            "P1-03_if_None_else_int_in_U_sym",
            "fn bad<T: Copy>(x: T, flag: Bool) -> T {\n    pair_u(if flag { Option::None } else { 1 }, x)\n}",
            "pair_u(if flag { Option::None } else { 1 }, x)",
            "Int",
        ),
        (
            "P1-03_if_None_else_OptionInt_in_OptionU_sym",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<T> {\n    wrap(if flag { Option::None } else { o })\n}",
            "wrap(if flag { Option::None } else { o })",
            "Int",
        ),
        (
            "P1-03_OptionSome_x_into_U_when_U_is_T",
            "fn bad<T: Copy>(x: T) -> T {\n    pair_u(Option::Some(x), x)\n}",
            "pair_u(Option::Some(x), x)",
            "Int",
        ),
        (
            "P1-03_nested_OptionU_vs_OptionInt_deep",
            "fn bad<T: Copy>(x: T, o: Option<Int>) -> Option<Option<T>> {\n    pair_u(o, Option::Some(Option::Some(x)))\n}",
            "pair_u(o, Option::Some(Option::Some(x)))",
            "Option<Int>",
        ),
        (
            "P1-03_sym_arg_has_T_vs_concrete_expectation",
            "fn take_o<U: Copy>(o: Option<U>) -> Option<U> { o }\nfn bad<T: Copy>(x: T) -> Int {\n    take_int_local(take_o(x))\n}",
            "take_o(x)",
            "Int",
        ),
        (
            "P1-03_ctrl_valid_sym",
            "fn bad<T: Copy>(x: T, o: Option<T>, flag: Bool) -> Option<T> {\n    pair_u(if flag { x } else { o }, Option::Some(x))\n}",
            "pair_u(if flag { x } else { o }, Option::Some(x))",
            "Int",
        ),
        (
            "P1-03_ctrl_valid_U_OptionT",
            "fn bad<T: Copy>(x: T, oo: Option<Option<T>>) -> Option<T> {\n    take(oo, Option::Some(x))\n}",
            "take(oo, Option::Some(x))",
            "Option<Int>",
        ),
    ];
    // Handle the special take_int_local case separately with extra prelude
    for (tag, fn_src, call_expr, cty) in cases {
        if tag == "P1-03_sym_arg_has_T_vs_concrete_expectation" {
            let extra = "fn take_int_local(x: Int) -> Int { x }\n";
            let p2 = format!("{prelude}{extra}");
            let fn_clean =
                fn_src.replace("fn take_o<U: Copy>(o: Option<U>) -> Option<U> { o }\n", "");
            let pre3 = format!("{p2}fn take_o<U: Copy>(o: Option<U>) -> Option<U> {{ o }}\n");
            triplet3(tag, &pre3, &fn_clean, call_expr, cty);
            continue;
        }
        triplet3(tag, prelude, fn_src, call_expr, cty);
    }
    println!("PROBE2_03_DONE");
}

#[test]
fn probe2_p1_02_pending_args_after_defer() {
    let prelude = concat!(
        "fn choose<U: Copy>(o: Option<U>, a: U, b: U) -> U { b }\n",
        "fn first3<U: Copy>(a: U, b: U, c: U) -> U { a }\n"
    );
    let cases = [
        (
            "P1-02_review_exact",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<Int> {\n    choose(if flag { Option::None } else { o }, Option::None, Option::Some(1))\n}",
            "choose(if flag { Option::None } else { o }, Option::None, Option::Some(1))",
            "Int",
        ),
        (
            "P1-02_pending_arg_after_deferred_arg",
            "fn bad<T: Copy>(x: T, flag: Bool, o: Option<Int>) -> Option<Int> {\n    first3(Option::None, Option::None, if flag { Option::None } else { o })\n}",
            "first3(Option::None, Option::None, if flag { Option::None } else { o })",
            "Int",
        ),
        (
            "P1-02_deferred_none_on_OptionU_slot_plus_wrong_OptionNone_branch_else",
            "fn bad<T: Copy>(x: T, flag: Bool) -> Option<T> {\n    first3(Option::None, if flag { Option::None } else { 1 }, Option::Some(x))\n}",
            "first3(Option::None, if flag { Option::None } else { 1 }, Option::Some(x))",
            "Int",
        ),
    ];
    for (tag, fn_src, call_expr, cty) in cases {
        triplet3(tag, prelude, fn_src, call_expr, cty);
    }
    println!("PROBE2_02_DONE");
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
fn probe2_p2_02_depth_on_64mib_stack() {
    // Sanity: non-generic 100/500 parens on 64 MiB stack
    for n in [100usize, 480, 511, 512, 513] {
        let p = wrap_parens("1", n);
        report(
            &format!("plain_parens_{n}"),
            &format!("fn main() {{ let x = {p}; discard x; }}\n"),
        );
    }
    for kind in ["paren", "block", "nested_if"] {
        for n in [32usize, 33, 40, 64, 100, 256, 480] {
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
            report(&format!("opt_none_join_{kind}_{n}"), &src);
        }
    }
    // tail_symbolic_type depth: `x: T` wrapped in parens/blocks inside `if` in `-> Int`
    for kind in ["paren", "block"] {
        for n in [32usize, 33, 64, 100] {
            let dx = if kind == "paren" {
                wrap_parens("x", n)
            } else {
                wrap_blocks("x", n)
            };
            let src = format!(
                "fn bad<T: Copy>(x: T, b: Bool) -> Int {{\n    if b {{ {dx} }} else {{ 1 }}\n}}\nfn main() {{}}\n"
            );
            report(&format!("tail_sym_if_{kind}_{n}"), &src);
        }
    }
    println!("PROBE2_05_DONE");
}

#[test]
fn probe2_p2_03_diagnostic_order_matrix() {
    let prelude = concat!(
        "variant ParseError { Bad }\n",
        "fn read() -> Result<Int, ParseError> { Result::Ok(1) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn zero_args() -> Int { 0 }\n",
        "fn two_ints(a: Int, b: Int) -> Int { a + b }\n"
    );
    let snippets = [
        (
            "review_missing_outer",
            "fn main() {\n    print(missing(id(read())));\n}",
        ),
        ("alone_discard", "fn main() {\n    discard id(read());\n}"),
        (
            "alone_let",
            "fn main() {\n    let x = id(read());\n    discard x;\n}",
        ),
        (
            "known_wrong_arity",
            "fn main() {\n    print(zero_args(id(read())));\n}",
        ),
        (
            "unknown_callee_2args",
            "fn main() {\n    print(missing2(1, id(read())));\n}",
        ),
        (
            "arg0_bad_then_noncopy",
            "fn main() {\n    print(two_ints(true, id(read())));\n}",
        ),
        (
            "noncopy_then_arg1_bad",
            "fn main() {\n    print(two_ints(id(read()), true));\n}",
        ),
        (
            "binary_lhs_wrong",
            "fn main() {\n    print(true + id(read()));\n}",
        ),
        (
            "if_cond_noncopy",
            "fn main() {\n    if id(read()) { print(1); }\n}",
        ),
        ("print_noncopy", "fn main() {\n    print(id(read()));\n}"),
        (
            "in_template_called",
            "fn f<T: Copy>(x: T) -> Int {\n    id(read())\n}\nfn main() {\n    print(f(1));\n}",
        ),
        (
            "in_template_uncalled",
            "fn f<T: Copy>(x: T) -> Int {\n    id(read())\n}\nfn main() {}",
        ),
        (
            "plain_missing_read",
            "fn main() {\n    print(missing(read()));\n}",
        ),
        (
            "plain_arity_read",
            "fn main() {\n    print(zero_args(read()));\n}",
        ),
        (
            "nested_opt_result_noncopy",
            "fn main() {\n    print(missing(id(Option::Some(read()))));\n}",
        ),
        (
            "infer_fail_and_unknown_callee",
            "fn pick<U: Copy>(x: U) -> U { x }\nfn main() {\n    print(missing3(pick(Option::None)));\n}",
        ),
        (
            "arity_err_and_unknown_callee",
            "fn pair_u<U: Copy>(a: U, b: U) -> U { a }\nfn main() {\n    print(missing4(pair_u(1)));\n}",
        ),
    ];
    for (tag, main_src) in snippets {
        let src = format!("{prelude}{main_src}\n");
        report(tag, &src);
    }
    println!("PROBE2_06_DONE");
}
