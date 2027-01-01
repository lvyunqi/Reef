//! Native AOT differential tests for generic template programs whose
//! definition-site `Copy`-precheck rules were aligned with the ordinary
//! checker in PRs #651, #655 and #658.
//!
//! Every generic program is compiled to a native Linux x86-64 executable and
//! compared with a handwritten monomorphic equivalent on exit status,
//! stdout and stderr, with expected stdout recorded independently.

#[path = "support/mod.rs"]
mod support;

use std::fs;
use std::time::Duration;

use support::*;

fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

macro_rules! require_linux {
    () => {
        if !supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

fn build_and_run(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let file_name = format!("{tag}.rf");
    let input = dir.join(&file_name);
    fs::write(&input, source).expect("write source");
    let built = reef(
        &dir,
        &[
            "build",
            input.to_str().expect("utf8 path"),
            "--edition=m2",
            "-o",
            tag,
        ],
    );
    assert_eq!(built.status, 0, "{tag} build failed:\n{}", built.err());
    run_program_with_timeout(&dir.join(tag), Duration::from_secs(5))
        .unwrap_or_else(|| panic!("{tag} did not terminate within 5s"))
}

fn assert_generic_matches_manual(tag: &str, generic: &str, manual: &str, expected: &str) {
    let g = build_and_run(&format!("{tag}_g"), generic);
    let m = build_and_run(&format!("{tag}_m"), manual);
    assert_eq!(g.status, 0, "{tag} generic exited nonzero: {}", g.err());
    assert_eq!(m.status, 0, "{tag} manual exited nonzero: {}", m.err());
    assert_eq!(
        (g.status, g.out(), g.err()),
        (m.status, m.out(), m.err()),
        "{tag}: generic and handwritten specializations diverged"
    );
    assert_eq!(g.out(), expected, "{tag}: unexpected stdout");
    assert_eq!(g.err(), "", "{tag}: unexpected stderr");
}

#[test]
fn symbolic_block_option_none_in_option_t_executes_natively() {
    require_linux!();
    let generic = concat!(
        "fn keep_none_block<T: Copy>(x: T, b: Bool) -> Option<T> {\n",
        "    if b { { let z = 1; Option::None } } else { Option::Some(x) }\n",
        "}\n",
        "fn show_o(o: Option<Int>) {\n",
        "    match o { Option::Some(v) => { print(v); }, Option::None => { print(-1); } }\n",
        "}\n",
        "fn show_b(o: Option<Bool>) {\n",
        "    match o { Option::Some(v) => { print(v); }, Option::None => { print(-2); } }\n",
        "}\n",
        "fn main() {\n",
        "    show_o(keep_none_block(42, true));\n",
        "    show_o(keep_none_block(42, false));\n",
        "    show_b(keep_none_block(true, true));\n",
        "    show_b(keep_none_block(true, false));\n",
        "}\n",
    );
    let manual = concat!(
        "fn keep_none_block_i(x: Int, b: Bool) -> Option<Int> {\n",
        "    if b { { let z = 1; Option::None } } else { Option::Some(x) }\n",
        "}\n",
        "fn keep_none_block_b(x: Bool, b: Bool) -> Option<Bool> {\n",
        "    if b { { let z = 1; Option::None } } else { Option::Some(x) }\n",
        "}\n",
        "fn show_o(o: Option<Int>) {\n",
        "    match o { Option::Some(v) => { print(v); }, Option::None => { print(-1); } }\n",
        "}\n",
        "fn show_b(o: Option<Bool>) {\n",
        "    match o { Option::Some(v) => { print(v); }, Option::None => { print(-2); } }\n",
        "}\n",
        "fn main() {\n",
        "    show_o(keep_none_block_i(42, true));\n",
        "    show_o(keep_none_block_i(42, false));\n",
        "    show_b(keep_none_block_b(true, true));\n",
        "    show_b(keep_none_block_b(true, false));\n",
        "}\n",
    );
    assert_generic_matches_manual("sym_blk_none", generic, manual, "-1\n42\n-2\ntrue\n");
}

#[test]
fn sibling_option_context_in_branch_join_executes_natively() {
    require_linux!();
    // PR #655: when `if` is checked in a bare U parameter slot (no outer
    // Option expectation), a left-hand branch of type Option<...> supplies
    // container context to a later bare `Option::None` branch.
    let generic = concat!(
        "fn id_t<U: Copy>(v: U) -> U { v }\n",
        "fn first_or<T: Copy>(o: Option<T>, d: T, b: Bool) -> T {\n",
        "    let w = id_t(if b { o } else { Option::None });\n",
        "    match w { Option::Some(x) => { x }, Option::None => { d } }\n",
        "}\n",
        "fn main() {\n",
        "    print(first_or(Option::None, 10, false));\n",
        "    print(first_or(Option::None, 10, true));\n",
        "    print(first_or(Option::Some(7), 10, false));\n",
        "    print(first_or(Option::Some(7), 10, true));\n",
        "    print(first_or(Option::None, true, false));\n",
        "    print(first_or(Option::Some(false), true, false));\n",
        "}\n",
    );
    let manual = concat!(
        "fn id_t_oi(v: Option<Int>) -> Option<Int> { v }\n",
        "fn id_t_ob(v: Option<Bool>) -> Option<Bool> { v }\n",
        "fn first_or_i(o: Option<Int>, d: Int, b: Bool) -> Int {\n",
        "    let w = id_t_oi(if b { o } else { Option::None });\n",
        "    match w { Option::Some(x) => { x }, Option::None => { d } }\n",
        "}\n",
        "fn first_or_b(o: Option<Bool>, d: Bool, b: Bool) -> Bool {\n",
        "    let w = id_t_ob(if b { o } else { Option::None });\n",
        "    match w { Option::Some(x) => { x }, Option::None => { d } }\n",
        "}\n",
        "fn main() {\n",
        "    print(first_or_i(Option::None, 10, false));\n",
        "    print(first_or_i(Option::None, 10, true));\n",
        "    print(first_or_i(Option::Some(7), 10, false));\n",
        "    print(first_or_i(Option::Some(7), 10, true));\n",
        "    print(first_or_b(Option::None, true, false));\n",
        "    print(first_or_b(Option::Some(false), true, false));\n",
        "}\n",
    );
    assert_generic_matches_manual(
        "sib_opt_ctx",
        generic,
        manual,
        "10\n10\n10\n7\ntrue\ntrue\n",
    );
}

#[test]
fn deferred_option_none_argument_recheck_executes_natively() {
    require_linux!();
    // PR #658: `unopt` has signature `(o: Option<A>, d: A) -> A`.
    // Passing `Option::Some(o)` (type `Option<Option<T>>`) as `d` binds `A`
    // to `Option<Option<T>>` via bare `A` position unification. Then:
    // - `unopt(Option::Some(Option::None), Option::Some(o))`: first parameter
    //   is `Option<Option<Option<T>>>`; `Option::Some` unwraps one layer to
    //   payload `Option<Option<T>>::None`, returned as `A`. Result: outer None.
    // - `unopt(Option::None, Option::Some(o))`: first parameter `None` of
    //   `Option<A>` matches `None` and returns fallback `d = Some(o)` of type
    //   `A = Option<Option<T>>`. Result: `Some(o)` (outer Some around `o`).
    let generic = concat!(
        "fn unopt<A: Copy>(o: Option<A>, d: A) -> A {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn nest_sel<T: Copy>(o: Option<T>, b: Bool) -> Option<Option<T>> {\n",
        "    if b {\n",
        "        unopt(Option::Some(Option::None), Option::Some(o))\n",
        "    } else {\n",
        "        unopt(Option::None, Option::Some(o))\n",
        "    }\n",
        "}\n",
        "fn show(o: Option<Option<Int>>) {\n",
        "    match o {\n",
        "        Option::None => { print(100); },\n",
        "        Option::Some(inner) => {\n",
        "            match inner {\n",
        "                Option::None => { print(200); },\n",
        "                Option::Some(v) => { print(v); },\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let o0: Option<Int> = Option::None;\n",
        "    let o9: Option<Int> = Option::Some(9);\n",
        "    show(nest_sel(o0, true));\n",
        "    show(nest_sel(o9, true));\n",
        "    show(nest_sel(o0, false));\n",
        "    show(nest_sel(o9, false));\n",
        "}\n",
    );
    let manual = concat!(
        "fn unopt_nn(o: Option<Option<Option<Int>>>, d: Option<Option<Int>>) -> Option<Option<Int>> {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { d } }\n",
        "}\n",
        "fn nest_sel(o: Option<Int>, b: Bool) -> Option<Option<Int>> {\n",
        "    if b {\n",
        "        unopt_nn(Option::Some(Option::None), Option::Some(o))\n",
        "    } else {\n",
        "        unopt_nn(Option::None, Option::Some(o))\n",
        "    }\n",
        "}\n",
        "fn show(o: Option<Option<Int>>) {\n",
        "    match o {\n",
        "        Option::None => { print(100); },\n",
        "        Option::Some(inner) => {\n",
        "            match inner {\n",
        "                Option::None => { print(200); },\n",
        "                Option::Some(v) => { print(v); },\n",
        "            }\n",
        "        }\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
        "    let o0: Option<Int> = Option::None;\n",
        "    let o9: Option<Int> = Option::Some(9);\n",
        "    show(nest_sel(o0, true));\n",
        "    show(nest_sel(o9, true));\n",
        "    show(nest_sel(o0, false));\n",
        "    show(nest_sel(o9, false));\n",
        "}\n",
    );
    assert_generic_matches_manual("def_none_recheck", generic, manual, "100\n100\n200\n9\n");
}
