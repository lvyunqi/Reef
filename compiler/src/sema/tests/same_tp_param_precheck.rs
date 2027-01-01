//! Regression tests for same-spelled `<T: Copy>` type parameters on nested
//! template calls: the callee's parameter type names (`param.ty`, `opt_inner`)
//! belong to the callee's own type parameter even when it is spelled `T`,
//! identically to the caller's parameter. Before this fix, calling a generic
//! function whose parameter is also named `T` (such as
//! `keep_opt<T: Copy>(o: Option<T>, d: T)` inside `fn f<T: Copy>(...)`) caused
//! precheck to treat the callee's `Option<T>` element as the caller's `T` and
//! reject concrete arguments like `keep_opt(Option::Some(delta), delta)` with
//! `E1137`, even though the monomorphized ordinary checker accepts them.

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

#[test]
fn same_named_callee_param_accepts_concrete_option_arg_in_caller_t() {
    // Exact reproduction from cross-feature AOT batch 10.
    let src = concat!(
        "fn keep_opt<T: Copy>(o: Option<T>, d: T) -> Option<T> {
",
        "    match o {
",
        "        Option::Some(v) => { Option::Some(v) },
",
        "        Option::None => { Option::Some(d) },
",
        "    }
",
        "}
",
        "fn apply<T: Copy>(t: T, delta: Int) -> Option<Int> {
",
        "    let eff = match keep_opt(Option::Some(delta), delta) {
",
        "        Option::Some(v) => { v },
",
        "        Option::None => { 0 },
",
        "    };
",
        "    Option::Some(eff)
",
        "}
",
        "fn main() {
",
        "    discard apply(1, 5);
",
        "}
",
    );
    check_m2(src).expect("same-named <T> callee with Option<Int> arg must pass precheck");
}

#[test]
fn same_named_callee_param_accepts_symbolic_option_arg_and_branches() {
    // Concrete Int argument from caller parameter and symbolic outer T both
    // flow through Option<T_callee> positions when caller's own parameter is T.
    let src = concat!(
        "fn wrap_some<T: Copy>(v: T) -> Option<T> { Option::Some(v) }
",
        "fn keep<T: Copy>(o: Option<T>, d: T) -> T {
",
        "    match o { Option::Some(x) => { x }, Option::None => { d } }
",
        "}
",
        "fn outer<T: Copy>(t: T, b: Bool, n: Int) -> Int {
",
        "    let a = keep(Option::Some(n), 3);
",
        "    let c = keep(if b { Option::Some(n) } else { Option::None }, 4);
",
        "    let d = match keep(wrap_some(Option::Some(n)), Option::Some(1)) {
",
        "        Option::Some(v) => { v },
",
        "        Option::None => { 0 },
",
        "    };
",
        "    a + c + d
",
        "}
",
        "fn main() {
",
        "    print(outer(true, false, 6));
",
        "    print(outer(2, true, 8));
",
        "}
",
    );
    check_m2(src).expect("same-named T callee with if/Option and outer T args must pass");
}

#[test]
fn same_named_callee_param_does_not_mask_real_type_errors() {
    // Passing a concrete Bool argument where concrete non-T parameter Int is
    // required must still fail (E1101), both in templates and plain callers.
    let src = concat!(
        "fn two<T: Copy>(n: Int, t: T) -> T { t }
",
        "fn outer<T: Copy>(t: T, b: Bool) -> T {
",
        "    two(b, t)
",
        "}
",
        "fn main() { print(outer(1, true)); }
",
    );
    let d = check_m2(src).expect_err("Bool into Int parameter must fail");
    assert_eq!(d.code, codes::E1101, "{d:?}");

    // Nested mismatched arity on a same-named template must still report E1103.
    let arity = concat!(
        "fn id2<T: Copy>(a: T, b: T) -> T { a }
",
        "fn outer<T: Copy>(t: T) -> T { id2(t) }
",
        "fn main() {}
",
    );
    let d2 = check_m2(arity).expect_err("wrong arity must still fail");
    assert_eq!(d2.code, codes::E1103, "{d2:?}");
}

#[test]
fn same_named_callee_param_rejects_genuine_caller_t_mismatch() {
    // A call whose two same-named-T parameters genuinely require the same
    // type (`c: T_caller` and `1: Int`) still rejects disagreeing substitution.
    let src = concat!(
        "fn choose<T: Copy>(a: T, b: T) -> T { a }
",
        "fn outer<T: Copy>(t: T) -> T { choose(t, 1) }
",
        "fn main() {}
",
    );
    let d = check_m2(src).expect_err("choose(t, 1) where t: T must still fail");
    assert!(
        matches!(d.code, codes::E1137 | codes::E1139),
        "expected E1137 or E1139, got {d:?}"
    );
}
